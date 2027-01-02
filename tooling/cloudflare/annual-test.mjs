// Exercise annual routing through the unchanged public HTTP entry point.
// Private bindings create synthetic identities and exercise lease races.
import { fixtureClass } from './fixture-classes.mjs'
import { setTimeout as delay } from 'node:timers/promises'
import assert from 'node:assert/strict'
import { generateKeyPairSync, randomBytes, randomUUID } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { Miniflare, convertV4MiniflareOptions } from 'miniflare'
import { queueOptions } from './queues.mjs'

const load = path => JSON.parse(readFileSync(path))
const cfg = load('apps/cloudflare/wrangler.staging.jsonc')
const build = process.argv[2] ?? '.local/worker'
const origin = 'http://127.0.0.1:9999'
// Instrument the *receivers* only in this harness. A Worker-only trace
// would miss calls from a year back to its policy or enrollment source.
const observe = `
  import * as worker from './index.js'
  export * from './index.js'
  export { default } from './index.js'
  const count = name => class {
    constructor(state, env) {
      this.receiver = new worker[name](state, env)
      this.storage = state.storage
      this.sql = state.storage.sql
      this.trace = env.OBSERVE
      this.analytics = env.SCHOOL_ANALYTICS
    }
    async fetch(request) {
      if (['SchoolNotifications','School'].includes(name) && request.url === 'https://local.invalid/installed') {
        return Response.json(this.sql.exec(
          "SELECT count(*) AS devices, count(*) FILTER (WHERE app='teacher' AND provider='fcm' AND profile='teacher-id' AND token='rotated-fixture-token') AS current FROM push_devices WHERE installation='phone'"
        ).one())
      }
      if (name === 'SchoolNotifications' && request.url === 'https://local.invalid/drained') {
        return Response.json(!this.sql.exec("SELECT 1 FROM object_outbox WHERE stream='_rows' AND delivered IS NULL LIMIT 1").toArray().length)
      }
      const trace = await this.trace.fetch("https://local.invalid/" + name)
      if (name === 'SchoolAnalytics' && trace.status === 503) {
        throw Error('Simulated analytics dispatch failure')
      }
      if (name === 'SchoolNotifications' && new URL(request.url).pathname === '/partition') {
        const {request:command} = await request.clone().json()
        if (command.authorizeThread) {
          const response = await this.receiver.fetch(request)
          if (response.status !== 200) return response
          const fault = await this.trace.fetch('https://local.invalid/expire-thread')
          if (fault.status !== 200) return response
          // Expire the real approval after issue, before the thread resumes it.
          const approval = await response.json()
          approval.ticket.until = 0
          return Response.json(approval)
        }
      }
      if (name === 'School' && new URL(request.url).pathname === '/partition') {
        const {request:command} = await request.clone().json()
        if (command.receive?.source.schoolFinance) {
          await this.trace.fetch('https://local.invalid/finance-project')
        }
        if (command.receive?.source.schoolNotifications) {
          const projection = await this.trace.fetch('https://local.invalid/project')
          if (projection.status !== 204) return projection
        }
        if (!this.interrupted && command.subscribe?.target.schoolAnalytics) {
          this.interrupted = true
          const response = await this.receiver.fetch(request)
          const {ticket} = await response.clone().json()
          const target = ticket.target
          const stub = this.analytics.getByName('v1/' + JSON.stringify(target))
          // Revoke the snapshot before its response reaches the cold reader.
          const invalidated = await stub.fetch('https://edaya.internal/partition', {
            method:'POST', body:JSON.stringify({version:1,target,request:{invalidate:ticket}})
          })
          if (invalidated.status !== 200) throw Error('Failed to invalidate in-flight lease')
          await invalidated.text()
          await this.trace.fetch('https://local.invalid/invalidated')
          return response
        }
      }
      return this.receiver.fetch(request)
    }
    alarm() { return this.receiver.alarm() }
  }
  export const Platform = count('Platform')
  export const School = count('School')
  export const SchoolAnalytics = count('SchoolAnalytics')
  export const SchoolYear = count('SchoolYear')
  export const SchoolNotifications = count('SchoolNotifications')
  export class SchoolFinance extends count('SchoolFinance') {
    async fetch(request) {
      if (request.url === 'https://local.invalid/prepare-billing') {
        // Seed a failed job. Distinguish
        // entering change recording from actually publishing a changed row.
        this.storage.transactionSync(() => {
          this.sql.exec("UPDATE fee_runs SET doc=json_set(doc,'$.status','failed','$.failureCode','AUTO_BILLING_FAILED') WHERE fee='supplies'")
          this.sql.exec("CREATE TABLE billing_trace(recordings INTEGER)")
          this.sql.exec("INSERT INTO billing_trace VALUES(0)")
          this.sql.exec("CREATE TRIGGER billing_record AFTER INSERT ON object_recording BEGIN UPDATE billing_trace SET recordings=recordings+1; END;")
        })
        await this.storage.deleteAlarm()
        return Response.json(this.sql.exec("SELECT id FROM fee_runs WHERE fee='supplies'").one())
      }
      if (request.url === 'https://local.invalid/billing-reminder') {
        this.sql.exec("INSERT INTO reminder_changes VALUES('assessment.due_soon','removed')")
        return Response.json(true)
      }
      if (request.url === 'https://local.invalid/billing-state') {
        const tables=['fee_runs','reminder_changes','message_deliveries','notification_outbox',
          'command_receipts','object_outbox']
        return Response.json(Object.fromEntries(tables.map(table=>
          [table,this.sql.exec('SELECT * FROM '+table+' ORDER BY rowid').toArray()])))
      }
      if (request.url === 'https://local.invalid/billing-trace') {
        return Response.json({
          ...this.sql.exec("SELECT recordings,(SELECT count(*) FROM reminder_changes WHERE resource='removed') AS notices FROM billing_trace").one(),
          pending:this.sql.exec("SELECT serial,attempt FROM object_outbox WHERE stream='_rows' AND delivered IS NULL").toArray(),
          armed:(await this.storage.getAlarm()) !== null,
        })
      }
      return super.fetch(request)
    }
  }
`
const bindings = {
  ...cfg.vars, PAUSE_API: 'false', PAUSE_SCHEDULER: 'false', PAUSE_JOBS: 'false', EDAYA_PUBLIC_ORIGIN: origin,
  EDAYA_SIGNING_KEY: generateKeyPairSync('ec', { namedCurve: 'P-256' })
    .privateKey.export({ format: 'der', type: 'pkcs8' }).toString('base64url'),
  ACCOUNT_SECURITY_KEYS: JSON.stringify({v1: randomBytes(32).toString('base64')}),
  BETTER_AUTH_SECRET: randomBytes(32).toString('hex'),
  EDAYA_INVITATION_SECRET: randomBytes(32).toString('hex'),
  EDAYA_FILE_SECRET: randomBytes(32).toString('hex'),
  REQUIRE_PRIVILEGED_TOTP: 'false', ALLOW_PUBLIC_ACCOUNT_REGISTRATION: 'true',
  AUTH_TERMS_MODE: 'off',
  EDAYA_PLATFORM_FIXTURES: JSON.stringify(load('testing/backend/fixtures/platform.json')),
}
const logs=[]
const options = (serviceBindings={}, {queueConsumers}={}) => convertV4MiniflareOptions({
  cf: false, host: '127.0.0.1', handleStructuredLogs:({message})=>logs.push(message),
  workers: [{
    name: cfg.name, compatibilityDate: cfg.compatibility_date, bindings, serviceBindings,
    r2Buckets: ['FILES'],
    queueProducers: queueOptions(cfg).queueProducers, queueConsumers,
    modules: [
      ...(serviceBindings.OBSERVE ? [{type:'ESModule',path:resolve(build,'observe.mjs'),contents:observe}] : []),
      { type: 'ESModule', path: resolve(build,'index.js') },
      { type: 'CompiledWasm', path: resolve(build,'index_bg.wasm') }
    ],
    durableObjects: Object.fromEntries(cfg.durable_objects.bindings.map(b =>
      [b.name, {className:fixtureClass(b.class_name),useSQLite:true}])),
    outboundService: () => { throw Error('Unexpected external request') }
  }]
})
const mf = new Miniflare(options())
const account = async (action, body, credential = '') => {
  const ns=await mf.getDurableObjectNamespace('ACCOUNTS')
  const response=await ns.get(ns.idFromName('v1/{"account":"fixture-runner"}')).fetch(
    'https://edaya.internal/dispatch', {method:'POST',body:JSON.stringify({action,body,credential,ip:'local'})})
  const result=await response.json()
  assert.ok(result.ok, action+' '+result.error)
  return result.ok
}
async function register(email) {
  const { delivery:{challenge,code} }=await account('otp/start',{kind:'email',value:email})
  const { body:{proof} }=await account('otp/verify',{challenge,code})
  const { credential,body:{user:{id}} }=await account('registration/complete',{challenge,proof})
  const { body:{accessToken} }=await account('access-token',{resource:origin},credential)
  return {id,credential,accessToken}
}
try {
  const user=await register('staff@example.test')
  const teacher=await register('teacher@example.test')
  const [fixture]=load('testing/backend/fixtures/schools.json')
  fixture.school.ownerSubjectId='owner'
  fixture.profiles[0].grants.push({permission:'SCHOOL_CONFIGURE',source:'manual',scopes:[{kind:'school'}]})
  fixture.school.financeCurrency='XOF'
  fixture.school.enforceScheduleConflicts=true
  fixture.years[1].startDate='2027-08-01T00:00:00.000Z'
  fixture.classes.push({...fixture.classes[1],id:'d',name:'Workshop'})
  fixture.subjects.push({...fixture.subjects[0],id:'literature-y2',academicYearId:'y2'})
  fixture.classSubjects.push({...fixture.classSubjects[0],id:'literature-d',classGroupId:'d',subjectId:'literature-y2'})
  fixture.lessons.push({...fixture.lessons[0],id:'lesson-2',classGroupId:'d',classSubjectId:'literature-d',
    startsAt:'2027-08-10T09:00:00.000Z',endsAt:'2027-08-10T10:00:00.000Z'})
  bindings.EDAYA_FIXTURES=JSON.stringify([fixture]).replaceAll('"owner"',JSON.stringify(user.id)).replaceAll('"t-account"',JSON.stringify(teacher.id))
  const calls=[]
  let failAnalytics=false
  await mf.setOptions(options({OBSERVE: req=>{
    const name=new URL(req.url).pathname.slice(1)
    calls.push(name)
    if (failAnalytics && name==='SchoolAnalytics') return new Response(null,{status:503})
    return new Response(null,{status:204})
  }}))
  const send=async (path,body,extra={})=>{
    const res=await mf.dispatchFetch(origin+'/core/'+path,{
      method:'POST',
      headers:{
        'Content-Type':'application/json','X-School-Id':'eden','X-Actor-Kind':'staff',
        'X-Actor-Id':'staff-id',Authorization:'Bearer '+user.accessToken,...extra
      },body:JSON.stringify(body)
    })
    return {status:res.status,data:await res.json()}
  }
  const ok=async (...args)=>{
    const {status,data}=await send(...args)
    assert.equal(status,200,args[0]+' '+JSON.stringify(data))
    return data
  }
  const roster='queries/get-attendance-roster'
  const a={classGroupId:'a'}
  const cold = await Promise.all(Array.from({length:4},()=>ok(roster,a)))
  for (const result of cold) assert.deepEqual(result.students,[])
  for (const owner of ['Platform','School','SchoolYear']) assert.ok(calls.includes(owner),owner)
  calls.length=0
  assert.deepEqual((await ok(roster,a)).students,[])
  assert.deepEqual(calls,['SchoolYear'],'a warm roster should resolve and authorize locally')
  const staffShell='queries/get-staff-shell-supplement'
  const shell=await ok(staffShell,{schoolId:'eden'})
  assert.ok(calls.includes('invalidated'), 'the first staff snapshot must be invalidated before delivery')
  assert.deepEqual(await ok(staffShell,{schoolId:'eden'}),shell)
  calls.length=0
  failAnalytics=true
  assert.deepEqual(await ok(staffShell,{schoolId:'eden'}),shell)
  assert.deepEqual(calls.filter(x=>['SchoolAnalytics','School'].includes(x)),['SchoolAnalytics','School'])
  assert.equal((await send(staffShell,{schoolId:'eden'},{'X-Actor-Id':'missing'})).status,403)
  failAnalytics=false
  assert.equal((await send(roster,a,{'X-Academic-Year-Id':'y2'})).status,403)
  assert.equal((await send(roster,a,{'X-School-Id':'unrelated'})).status,403)
  {
    const school='commands/generate-school-timetable'
    const single='commands/generate-class-group-timetable'
    const header=year=>({'X-Academic-Year-Id':year})
    const future={academicYearId:'y3',startDate:'2028-09-15',endDate:'2028-09-22',
      options:{generationMode:'free',enforceWorkloadFulfillment:false}}
    const missing={status:409,data:{code:'ACADEMIC_YEAR_NOT_FOUND',message:'Academic year was not found'}}
    const denied={status:403,data:{code:'forbidden',message:'Operation is not permitted'}}
    const absentClass={status:409,data:{code:'TIMETABLE_SCOPE_NOT_FOUND',message:'Class group or academic year was not found'}}
    const mismatch={status:409,data:{code:'CLASS_GROUP_ACADEMIC_YEAR_MISMATCH',
      message:'Class group does not belong to the selected academic year'}}
    for (const headers of [{},{},header('y1')]) assert.deepEqual(await send(school,future,headers),missing)
    for (const headers of [header('y2'),header('y3'),{'X-Actor-Id':'missing'}]) {
      assert.deepEqual(await send(school,future,headers),denied)
    }
    assert.deepEqual(await ok('entities/calendar-events/list',{academicYearId:'y3'}),[])
    assert.deepEqual(await send(school,{...future,classGroupIds:['a']}),missing)
    assert.deepEqual(await send(single,{...future,...a}),absentClass)
    const other={...future,academicYearId:'y2'}
    assert.deepEqual(await send(school,{...other,classGroupIds:['a']}),absentClass)
    assert.deepEqual(await send(single,{...other,...a},header('y1')),mismatch)
    assert.deepEqual(await send(single,{...other,...a},header('y2')),denied)
    assert.deepEqual(await send(single,{...other,...a},{'X-Actor-Id':'missing'}),denied)
    await ok('entities/academic-years/save',{...fixture.years[1],id:'y3',name:'2028-2029',
      startDate:'2028-09-01',endDate:'2029-08-31'})
    for (const headers of [{},header('y3')]) {
      assert.deepEqual(await ok(school,future,headers),{academicYearId:'y3',classGroups:[],skippedClassGroupIds:[]})
    }
    assert.deepEqual(await send(school,future,header('y1')),denied)
    const current={...future,academicYearId:'y1',startDate:'2027-03-01',endDate:'2027-03-15'}
    assert.equal((await ok(single,{...current,...a},header('y1'))).classGroupId,'a')
    assert.deepEqual((await ok(school,{...current,classGroupIds:['a']})).classGroups.map(g=>g.classGroupId),['a'])
    // Move an unused class after warming its original roster.
    const saveClass=academicYearId=>ok('commands/create-class-group',{
      schoolId:'eden',id:'mobile',name:'Mobile',capacity:8,attendanceMode:'daily',gradeLevelId:'g2',academicYearId,
    })
    const mobile={classGroupId:'mobile'}
    await saveClass('y1')
    assert.deepEqual((await ok(roster,mobile,header('y1'))).students,[])
    await saveClass('y3')
    const moved=await send(single,{...future,...mobile},header('y3'))
    assert.equal(moved.status,409)
    assert.equal(moved.data.code,'TIMETABLE_NO_TEACHING_SLOTS')
    assert.deepEqual((await ok(roster,mobile,header('y3'))).students,[])
    assert.deepEqual(await send(roster,mobile,header('y1')),denied)
    console.log('Annual routing preserved missing year and class conflicts, denied invalid actors and used the new year without restart')
  }
  const times={startsAt:'2027-08-12T09:00:00.000Z',endsAt:'2027-08-12T10:00:00.000Z'}
  const lessonIds=['lesson-1','lesson-2']
  const moves=await Promise.all(lessonIds.map(lessonSessionId=>send('commands/reschedule-occurrence',{lessonSessionId,...times})))
  assert.deepEqual(moves.map(r=>r.status).sort(),[200,409],JSON.stringify(moves))
  assert.equal(moves.find(r=>r.status===409).data.code,'SCHEDULE_CONFLICT')
  for (const [i,id] of lessonIds.entries()) {
    const session=await ok('entities/lesson-sessions/one',{id})
    assert.equal(session.startsAt,moves[i].status===200 ? times.startsAt : fixture.lessons[i].startsAt)
  }
  const teacherHeaders={
    'X-Actor-Id':'teacher-id','X-Actor-Kind':'teacher','X-Academic-Year-Id':'y1',
    Authorization:'Bearer '+teacher.accessToken,
  }
  const guardian={'X-Actor-Kind':'guardian','X-Actor-Id':'guardian-id'}
  // Before enrollment only the Teacher belongs to class A. Hold the dispatch
  // receipt on its way to School so every inbox read overlaps that write.
  {
    const receiptInFlight=Promise.withResolvers()
    const release=Promise.withResolvers()
    const deliveries=[]
    await mf.setOptions(options({
      OBSERVE:async req=>{
        if (deliveries.length && new URL(req.url).pathname==='/project') {
          receiptInFlight.resolve()
          await release.promise
        }
        return new Response(null,{status:204})
      },
      TEST_TRANSPORT:async req=>{
        if (new URL(req.url).pathname==='/controls') return Response.json({subjects:[]})
        assert.equal(new URL(req.url).pathname,'/deliver')
        deliveries.push((await req.json()).destination)
        return Response.json({})
      }
    },queueOptions(cfg)))
    const announcementId='teacher-notice'
    await ok('commands/create-announcement',{id:announcementId,schoolId:'eden',title:'Trip',content:'Meet at nine'})
    await ok('commands/add-target',{announcementId,id:'class-a',targetKind:'class_group',targetId:'a'})
    const inbox='entities/message-deliveries/'
    const read=action=>ok(inbox+action,{announcementId},teacherHeaders)
    let timer,reads
    try {
      const deadline=new Promise((_,reject)=>{
        timer=setTimeout(()=>reject(Error('Timed out waiting for dispatch or concurrent inbox reads')),10000)
      })
      await Promise.race([ok('commands/publish-announcement',{announcementId}),deadline])
      await Promise.race([receiptInFlight.promise,deadline])
      const concurrent=Promise.all(Array.from({length:4},()=>
        Promise.all([read('list'),read('one'),read('count')])
      ))
      reads=await Promise.race([concurrent,deadline])
    } finally {
      clearTimeout(timer)
      release.resolve()
    }
    const id=reads[0][1].id
    for (const [list,one,count] of reads) {
      assert.deepEqual(list.map(row=>row.id),[id])
      assert.equal(one.id,id)
      assert.equal(one.recipientId,'teacher-id')
      assert.equal(count.count,1)
    }
    assert.deepEqual(await ok(inbox+'list',{id},guardian),[])
    const mark='commands/mark-delivery-read'
    assert.equal((await send(mark,{deliveryId:id},guardian)).status,403)
    const installation={appId:'teacher',provider:'fcm',installationId:'phone',token:'fixture-token'}
    const install=()=>send('commands/register-push-device',installation,teacherHeaders)
    const acknowledge=()=>send(mark,{deliveryId:id},teacherHeaders)
    const statuses=[]
    for (const trial of [[install],[install,install],[install,acknowledge,install]]) {
      const replies=await Promise.all(trial.map(request=>request()))
      statuses.push(replies.map(r=>r.status))
      installation.token='rotated-fixture-token'
    }
    // Check both durable copies after reload. The initial row has a different token.
    let fault
    const held=Promise.withResolvers()
    await mf.setOptions(options({OBSERVE:async req=>{
      if(fault && new URL(req.url).pathname==='/project') {
        if (fault==='timeout') await held.promise
        else return new Response('private peer reply',{status:fault==='peer_refused' ? 503 : 200})
      }
      return new Response(null,{status:204})
    }}))
    for (const [binding,target] of [['SCHOOL_NOTIFICATIONS',{schoolNotifications:'eden'}],['SCHOOLS',{school:'eden'}]]) {
      const ns=await mf.getDurableObjectNamespace(binding)
      const owner=ns.get(ns.idFromName('v1/'+JSON.stringify(target)))
      const saved=await (await owner.fetch('https://local.invalid/installed')).json()
      assert.deepEqual(saved,{devices:1,current:1},binding)
    }
    const {readAt}=await ok(inbox+'one',{id},teacherHeaders)
    assert.deepEqual(statuses,[[200],[200,200],[200,200,200]])
    await ok(mark,{deliveryId:id},teacherHeaders)
    assert.ok(readAt)
    const pending=await mf.getDurableObjectNamespace('SCHOOL_NOTIFICATIONS')
    const sender=pending.get(pending.idFromName('v1/{"schoolNotifications":"eden"}'))
    const drained=async()=> (await sender.fetch('https://local.invalid/drained')).json()
    for (const stage of ['peer_refused','invalid_reply','timeout']) {
      fault=stage
      logs.length=0
      installation.token='private-synthetic-token-'+stage
      // A stalled peer must release the foreground request before we unblock it.
      try {
        const response=await Promise.race([install(),delay(9000,null,{ref:false})])
        assert.equal(response?.status,500,stage)
      } finally {
        fault=undefined
        if (stage==='timeout') held.resolve()
      }
      const failures=()=>logs.filter(line=>line.includes('outbox.failure'))
      for(let n=0;n<50 && !failures().length;n++) await delay(20)
      assert.deepEqual(failures(),['outbox.failure operation=push_register stage='+stage])
      assert.doesNotMatch(logs.join('\n'),/private peer reply|private-synthetic-token|teacher-id|teacher@example|https?:|phone|eden/)
      // Recovery runs from the persisted event without repeating registration.
      for(let n=0;n<100 && !(await drained());n++) await delay(50)
      assert.ok(await drained(),stage)
    }
    await mf.setOptions(options())
    assert.equal((await ok(inbox+'one',{id},teacherHeaders)).readAt,readAt)
    assert.deepEqual(deliveries,['teacher@example.test'])
    console.log('Concurrent Teacher inbox reads, private delivery and persisted read status passed')
  }
  const admission=studentId=>send('commands/enroll-student',{
    studentId,...a,id:'e-'+studentId,enrolledAt:'2026-09-01T00:00:00Z'
  })
  const race=await Promise.all(['s1','s2'].map(admission))
  assert.equal(race.filter(x=>x.status===200).length,1,JSON.stringify(race))
  assert.equal((await ok(roster,a)).students.length,1)
  const studentId=race[0].status===200?'s1':'s2'
  const draft={
    requestId:randomUUID(),expectedVersion:0,occurrence:{kind:'daily',...a,date:'2026-09-02'},
    entries:[{status:'absent',studentId}]
  }
  const saved=await ok('commands/save-attendance-draft',draft)
  const submission={...draft,requestId:randomUUID(),expectedVersion:saved.version}
  const sheet=await ok('commands/submit-attendance',submission)
  assert.deepEqual(await ok('commands/submit-attendance',submission),sheet)
  const detail='queries/get-attendance-sheet-detail'
  const selector={sheetId:sheet.id}
  const view=await ok(detail,selector)
  assert.equal((await send(detail,selector,{'X-Academic-Year-Id':'y2'})).status,403)
  await mf.setOptions(options())
  assert.deepEqual(await ok(detail,selector),view)
  const start={requestId:randomUUID(),destination:'teacher',studentId,teacherId:'teacher-id',subject:'School trip',body:'What time?'}
  const thread=await ok('commands/start-conversation',start,guardian)
  assert.equal((await ok('commands/start-conversation',start,guardian)).id,thread.id)
  const changed=await send('commands/start-conversation',{...start,body:'Different body'},guardian)
  assert.equal(changed.status,409,JSON.stringify(changed.data))
  const conversationId=thread.id
  const replies=await Promise.all(['Nine','Ten'].map(body=>send('commands/reply-conversation',{
    body,conversationId,expectedVersion:thread.version,requestId:randomUUID()
  },teacherHeaders)))
  assert.deepEqual(replies.map(r=>r.status).sort(),[200,409],JSON.stringify(replies))
  const index=await ok('queries/list-conversations',{search:'trip'},guardian)
  assert.ok(JSON.stringify(index).includes(conversationId))
  const inspectThread=()=>ok('queries/get-conversation',{conversationId},guardian)
  const beforeRead=await inspectThread()
  assert.equal(beforeRead.conversation.unread,true)
  assert.deepEqual(beforeRead.messages.map(m=>m.sequence),[1,2])
  {
    let expire=false
    await mf.setOptions(options({OBSERVE:req=>{
      if (expire && new URL(req.url).pathname==='/expire-thread') {
        expire=false
        return new Response(null,{status:200})
      }
      return new Response(null,{status:204})
    }}))
    const expired=async (path,body)=>{
      expire=true
      const result=await send(path,body,teacherHeaders)
      assert.equal(expire,false,'the inbox must have issued an approval for '+path)
      assert.equal(result.status,403,JSON.stringify(result.data))
    }
    const read='queries/get-conversation'
    const current=await ok(read,{conversationId},teacherHeaders)
    await expired(read,{conversationId})
    await expired('commands/reply-conversation',{
      conversationId,expectedVersion:current.conversation.version,requestId:randomUUID(),body:'Late reply'
    })
    assert.deepEqual(await ok(read,{conversationId},teacherHeaders),current)
    assert.deepEqual(await inspectThread(),beforeRead)
    await mf.setOptions(options())
    console.log('Expired Teacher approvals refused before read or reply and fresh reads unchanged')
  }
  await ok('commands/mark-conversation-read',{conversationId,throughSequence:2},guardian)
  await ok('commands/mark-conversation-read',{conversationId,throughSequence:1},guardian)
  assert.equal((await inspectThread()).conversation.unread,false)
  // The School projection materializes each note once, including after a
  // repeated opening, a conflicting reply and two read-position changes.
  {
    const schools=await mf.getDurableObjectNamespace('SCHOOLS')
    const school={school:'eden'}
    const source=schools.get(schools.idFromName('v1/'+JSON.stringify(school)))
    const request={subscribe:{target:{schoolAnalytics:'eden'},scope:'school',initial:true,versions:{}}}
    const projection=await source.fetch('https://edaya.internal/partition',{
      method:'POST',body:JSON.stringify({version:1,target:school,request})
    })
    assert.equal(projection.status,200)
    const {payload}=await projection.json()
    const notices=payload.tables.message_deliveries.map(row=>JSON.parse(row[1]))
      .filter(row=>row.eventKey==='conversation.message')
      .map(row=>[row.sourceKey,row.recipientId]).sort()
    assert.deepEqual(notices,[
      ['conversation.message:'+conversationId+':1','teacher-id'],
      ['conversation.message:'+conversationId+':2','guardian-id']
    ])
  }
  const ledger='queries/get-student-finance-summary'
  const yearArgs={academicYearId:'y1',studentId}
  assert.equal((await ok(ledger,yearArgs)).available.amount,0)
  const payment={...yearArgs,id:'cash',amount:300,method:'cash',paymentDate:'2026-11-01T10:30:00.000Z',reference:'RC001'}
  const receipt=await ok('commands/record-payment',payment)
  // The first reply is unavailable to the retrying caller during maintenance.
  bindings.PAUSE_API='true'
  await mf.setOptions(options())
  assert.equal((await send('commands/record-payment',payment)).status,503)
  bindings.PAUSE_API='false'
  await mf.setOptions(options())
  assert.deepEqual(await ok('commands/record-payment',payment),receipt)
  assert.equal((await ok(ledger,yearArgs)).available.amount,300)
  console.log('One payment and identical receipt after maintenance and replay')
  const overview='queries/get-school-overview'
  const overviewArgs={academicYearId:'y1',schoolId:'eden',referenceDate:'2026-09-02'}
  await ok(overview,overviewArgs)
  await ok('queries/get-student-profile',{studentId})
  const teacherDraft={
    ...draft,requestId:randomUUID(),occurrence:{...draft.occurrence,date:'2026-09-03'}
  }
  const save='commands/save-attendance-draft'
  const existing=await ok(save,teacherDraft,teacherHeaders)
  await ok('commands/update-teacher-status',{teacherId:'teacher-id',isActive:false})
  assert.ok([401,403].includes((await send(save,teacherDraft,teacherHeaders)).status))
  await ok('commands/update-teacher-status',{teacherId:'teacher-id',isActive:true})
  assert.deepEqual(await ok(save,teacherDraft,teacherHeaders),existing)
  await ok('commands/remove-teacher-assignment',{teacherAssignmentId:'home-a'})
  assert.ok([401,403].includes((await send(save,teacherDraft,teacherHeaders)).status))
  // The subject assignment independently grants access to this thread.
  await ok('queries/get-conversation',{conversationId},teacherHeaders)
  await ok('commands/remove-teacher-assignment',{teacherAssignmentId:'lit-a'})
  const revoked=await send('queries/get-conversation',{conversationId},teacherHeaders)
  assert.equal(revoked.status,403,JSON.stringify(revoked.data))
  const denied=await send('commands/reply-conversation',{
    conversationId,expectedVersion:2,requestId:randomUUID(),body:'After removal'
  },teacherHeaders)
  assert.equal(denied.status,403,JSON.stringify(denied.data))
  assert.equal((await inspectThread()).messages.length,2)
  const ns=await mf.getDurableObjectNamespace('PLATFORM')
  const platform=ns.get(ns.idFromName('v1/"platform"'))
  const suspend=async (active,revision)=>{
    const response=await platform.fetch('https://edaya.internal/dispatch',{
      method:'POST',
      body:JSON.stringify({
        principal:{subject:'admin',assurance:'verified'},
        method:'POST',path:'/core/platform/schools/update',
        body:{schoolId:'eden',active,revision,requestId:randomUUID(),organizationId:'org',reason:'Test a policy change'}
      })
    })
    assert.equal(response.status,200,await response.text())
  }
  await suspend(false,1)
  assert.equal((await send(roster,a)).data.code,'SCHOOL_SUSPENDED')
  const missingYear={academicYearId:'unpublished',startDate:'2028-09-15',endDate:'2028-09-22'}
  assert.equal((await send('commands/generate-school-timetable',missingYear)).data.code,'SCHOOL_SUSPENDED')
  for(const [path,body,headers] of [[ledger,yearArgs],[overview,overviewArgs],['queries/list-conversations',{},guardian],['queries/get-conversation',{conversationId},guardian]]){
    assert.equal((await send(path,body,headers)).data.code,'SCHOOL_SUSPENDED',path)
  }
  await suspend(true,2)
  assert.deepEqual(await ok(detail,selector),view)
  const rendered='%PDF-1.4\n%synthetic school certificate\n%%EOF'
  const pdf = async req => {
    if (new URL(req.url).pathname==='/controls') return Response.json({subjects:[]})
    assert.equal(new URL(req.url).pathname,'/pdf')
    assert.ok((await req.json()).html)
    return new Response(rendered,{headers:{'Content-Type':'application/pdf'}})
  }
  await mf.setOptions(options({TEST_TRANSPORT:pdf}))
  const enrollmentId='e-'+studentId
  const certificate={id:'official',locale:'en',requestId:'certificate',sourceId:enrollmentId,templateKey:'schooling-certificate.v1'}
  const request='commands/request-document-issuance'
  const issued=await ok(request,certificate)
  assert.equal(issued.number,'SCHOOLIN-2026-2027-000001')
  assert.equal((await ok(request,certificate)).number,issued.number)
  for(let n=0;n<40;n++){
    const document=await ok('queries/get-document-issuance',{id:issued.id})
    if(document.status==='ready') break
    await new Promise(done=>setTimeout(done,250))
  }
  const grant=await ok('queries/grant-document-download',{id:issued.id})
  const file=await mf.dispatchFetch(grant.downloadUrl)
  assert.equal(file.status,200)
  assert.equal(file.headers.get('cache-control'),'private, no-store')
  assert.equal(await file.text(),rendered)
  const invalid=new URL(grant.downloadUrl)
  invalid.pathname=invalid.pathname.slice(0,-6)
  assert.ok([400,401,403,404].includes((await mf.dispatchFetch(invalid)).status))
  const b={classGroupId:'b'}
  assert.deepEqual((await ok(roster,b)).students,[])
  // A class-level reservation excludes other classes across all years.
  const createdAt='2026-10-01T00:00:00.000Z'
  await ok('entities/resources/save',{id:'room',schoolId:'eden',kind:'location',name:'Room 7',createdAt})
  const reservations=await Promise.all(['a','b'].map(classGroupId=>send('entities/resource-assignments/save',{
    id:'reserve-'+classGroupId,resourceId:'room',classGroupId,createdAt
  })))
  assert.deepEqual(reservations.map(r=>r.status).sort(),[200,409],JSON.stringify(reservations))
  assert.equal(reservations.find(r=>r.status===409).data.code,'RESOURCE_ALREADY_ASSIGNED_TO_CLASS')
  const promote='commands/promote-student'
  const promotion={enrollmentId,nextEnrollmentId:'next',nextClassGroupId:'b',effectiveAt:'2027-09-01T00:00:00.000Z'}
  assert.equal((await send(promote,{...promotion,nextEnrollmentId:enrollmentId})).data.code,'ENROLLMENT_ID_ALREADY_EXISTS')
  assert.equal((await ok(roster,a)).students.length,1)
  assert.equal((await ok(promote,promotion)).academicYearId,'y2')
  assert.equal((await ok(roster,b)).students.length,1)
  const refund={accountId:receipt.accountId,id:'refund',amount:100,method:'cash',paymentDate:'2026-11-03T10:30:00.000Z'}
  const disbursement=await ok('commands/refund-available-balance',refund)
  assert.deepEqual(await ok('commands/refund-available-balance',refund),disbursement)
  assert.equal((await ok(ledger,yearArgs)).available.amount,200)
  assert.equal((await ok(ledger,{studentId,academicYearId:'y2'})).available.amount,0)
  // The sheet retains its marks. Its roster lists currently active students.
  assert.deepEqual(await ok(detail,selector),{...view,students:[]})
  const batch=await ok('imports/create',{academicYearId:'y2',enrollmentEffectiveDate:'2027-09-20'})
  const csv='identifier,first_name,last_name,class_id\nNEW,Import,Test,c\n'
  const upload={batchId:batch.id,type:'students',fileName:'source.csv',base64:Buffer.from(csv).toString('base64')}
  const imported=await ok('imports/submit',upload)
  assert.equal((await ok('imports/submit',upload)).id,imported.id)
  const bucket=await mf.getR2Bucket('FILES')
  const prefix='rust/imports/schools/eden/imports/'+batch.id+'/'
  assert.deepEqual((await bucket.list({prefix})).objects.map(o=>o.key),[prefix+imported.id])
  assert.equal(await (await bucket.get(prefix+imported.id)).text(),csv)
  const preview=await ok('imports/validate',{batchId:batch.id})
  assert.deepEqual(preview.counts,{pending:1})
  const {revision,previewDigest}=preview.batch
  await ok('imports/confirm',{batchId:batch.id,revision,previewDigest})
  const c={classGroupId:'c'}
  for(let n=0;n<40 && !(await ok(roster,c)).students.length;n++){
    await new Promise(done=>setTimeout(done,250))
  }
  assert.equal((await ok(roster,c)).students.length,1)
  assert.equal((await ok(roster,b)).students.length,1)
  assert.equal((await ok(ledger,yearArgs)).available.amount,200)
  const codes=[]
  const capture=async req=>{
    if (new URL(req.url).pathname==='/controls') return Response.json({subjects:[]})
    assert.equal(new URL(req.url).pathname,'/code')
    codes.push(await req.json())
    return new Response('{}')
  }
  bindings.PAUSE_JOBS='true'
  await mf.setOptions(options({TEST_TRANSPORT:capture}))
  const address={kind:'email',value:'shared-contact@example.test'}
  const verification='me/messaging/verify'
  const pending=await ok(verification,address,guardian)
  assert.equal(codes.length,1)
  assert.equal(codes[0].challenge,pending.challenge)
  const limit=await send(verification,address,teacherHeaders)
  assert.equal(limit.data.code,'rate_limited',JSON.stringify(limit.data))
  const confirm={challenge:pending.challenge,code:codes[0].code}
  await ok('me/messaging/confirm',confirm,guardian)
  assert.equal((await send('me/messaging/confirm',confirm,guardian)).data.code,'invalid_code')
  const settings=await ok('me/messaging/preferences',{locale:'fr'},guardian)
  await mf.setOptions(options())
  assert.deepEqual(await ok('me/messaging/preferences',{},guardian),settings)
  // Eight full pages used to roll back and return 500 even after the
  // last acknowledgement. Registration must succeed on its first attempt.
  const schools=await mf.getDurableObjectNamespace('SCHOOLS')
  const school={school:'eden'}
  const source=schools.get(schools.idFromName('v1/'+JSON.stringify(school)))
  let earliestExpiry=Infinity
  for (let i=0;i<256;i++) {
    const target={conversation:['eden','fanout-'+i]}
    const request={subscribe:{target,scope:'school',initial:true,versions:{}}}
    const response=await source.fetch('https://edaya.internal/partition',{
      method:'POST',body:JSON.stringify({version:1,target:school,request})
    })
    assert.equal(response.status,200)
    earliestExpiry=Math.min(earliestExpiry,(await response.json()).ticket.until)
  }
  const registration={id:'fanout-student',schoolId:'eden',firstName:'Synthetic',lastName:'Fanout',
    requestId:'fanout-registration',createdAt:'2026-09-01T00:00:00.000Z'}
  const student=await ok('commands/register-student',registration)
  assert.equal(student.id,registration.id)
  assert.ok(Date.now()<earliestExpiry,'subscriptions must still be live')
  assert.deepEqual(await ok('commands/register-student',registration),student)
  // Jobs are paused. Block delivery of the retry projection after local
  // commit, while the finance owner's School reference is still valid.
  {
    const projecting=Promise.withResolvers()
    const release=Promise.withResolvers()
    let hold=false
    await mf.setOptions(options({OBSERVE:async req=>{
      if (hold && new URL(req.url).pathname==='/finance-project') {
        projecting.resolve('pending')
        await release.promise
      }
      return new Response(null,{status:204})
    }}))
    await ok('commands/create-catalog-service',{
      id:'supplies',name:'Supplies',currency:'XOF',defaultPrice:500,academicYearId:'y1',status:'active',
      billingTerms:{kind:'one_time',installments:[{label:'Supplies',percentage:100,dueDate:'2026-09-01'}]},
      autoBilling:{mode:'matching',gradeLevelIds:['g0']},
    })
    const finance=await mf.getDurableObjectNamespace('SCHOOL_FINANCE')
    const owner=finance.get(finance.idFromName('v1/{"schoolFinance":"eden"}'))
    const probe=async path=>(await owner.fetch('https://local.invalid/'+path)).json()
    const trace=()=>probe('billing-trace')
    const {id}=await probe('prepare-billing')
    const readOptions=()=>ok('commands/get-auto-billing-options',{})
    const readRuns=()=>ok('commands/get-fee-auto-billing',{catalogServiceId:'supplies'})
    const warm={recordings:0,notices:0,pending:[],armed:false}
    assert.deepEqual(await trace(),warm)
    const optionsBefore=await readOptions()
    assert.equal(optionsBefore.canConfigureAutomatic,true)
    assert.deepEqual(await trace(),warm,'warm billing options')
    const failed=await readRuns()
    assert.equal(failed.runs[0].id,id)
    assert.equal(failed.runs[0].status,'failed')
    assert.deepEqual(await trace(),warm,'warm billing runs')

    await probe('billing-reminder')
    const withNotice={...warm,notices:1}
    assert.deepEqual(await readOptions(),optionsBefore)
    assert.deepEqual(await trace(),withNotice)
    assert.deepEqual(await readRuns(),failed)
    assert.deepEqual(await trace(),withNotice)
    const retryPath='commands/retry-auto-billing'
    const command={runId:id,requestId:'retry'}
    const beforeDenial=await probe('billing-state')
    for (const headers of [guardian,{'X-Actor-Id':'missing'}]) {
      assert.equal((await send(retryPath,command,headers)).status,403)
      assert.deepEqual(await probe('billing-state'),beforeDenial)
      assert.deepEqual(await trace(),withNotice,'denied retry on idle finance owner')
    }
    console.log('Guardian and missing actor retries returned 403, preserved billing state and left the idle alarm off')
    hold=true
    const retry=ok(retryPath,command)
    try {
      assert.equal(await Promise.race([projecting.promise,retry]),'pending')
      const committed=await trace()
      assert.equal(committed.recordings,1)
      assert.equal(committed.notices,0)
      assert.equal(committed.armed,true)
      assert.equal(committed.pending.length,1)
      assert.deepEqual(await readOptions(),optionsBefore)
      assert.deepEqual(await trace(),committed,'pending billing options')
      const {runs}=await readRuns()
      assert.equal(runs.length,1)
      assert.equal(runs[0].id,id)
      assert.equal(runs[0].status,'pending')
      assert.deepEqual(await trace(),committed,'pending billing runs')
    } finally {
      release.resolve()
    }
    assert.deepEqual(await retry,{id})
    const delivered=await trace()
    assert.deepEqual(delivered.pending,[])
    assert.equal((await send(retryPath,command,{'X-Actor-Id':'missing'})).status,403)
    assert.deepEqual(await trace(),delivered)
    console.log('Billing POST reads each recorded 0 changes and left reminders untouched. Warm alarm off, one retry projection preserved until release. Retry recorded once, processed one reminder and armed recovery. Denied replay left state unchanged')
  }
  await account('sign-out',{},user.credential)
  assert.equal((await send(roster,a)).status,401)
  console.log('Annual routing, promotion, revocation, thread race, finance, analytics, issuance, R2 import, preferences, eviction and sign-out passed')
} finally {
  await mf.dispose()
}
