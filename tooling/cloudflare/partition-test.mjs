// Run the compiled Rust classes in workerd with SQLite and synthetic data.
import { fixtureClass } from './fixture-classes.mjs'
import assert from 'node:assert/strict'
import { randomBytes } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { Miniflare, convertV4MiniflareOptions } from 'miniflare'

const build = process.argv[2] ?? '.local/worker'
const cfg = JSON.parse(readFileSync('apps/cloudflare/wrangler.staging.jsonc'))
const addresses = {
  PLATFORM: 'platform',
  ACCOUNTS: { account: 'fixture-1' },
  IDENTIFIERS: { identifier: ['phone', 'a'.repeat(64)] },
  SCHOOLS: { school: 's' },
  SCHOOL_YEARS: { schoolYear: ['s', '2026'] },
  SCHOOL_FINANCE: { schoolFinance: 's' },
  SCHOOL_NOTIFICATIONS: { schoolNotifications: 's' },
  SCHOOL_ANALYTICS: { schoolAnalytics: 's' },
  CONVERSATIONS: { conversation: ['s', 'c'] },
  DELIVERY_LIMITERS: { deliveryLimiter: ['email', 'shared'] },
}
const pause = { PAUSE_API: 'true', PAUSE_SCHEDULER: 'true', PAUSE_JOBS: 'true' }
// Keep observations and failure injection outside the Worker and its protocol.
const observe = `
  import * as worker from './index.js'
  export * from './index.js'
  export { default } from './index.js'
  const watch = name => class {
    constructor(state, env) {
      this.owner = new worker[name](state, env)
      this.storage = state.storage
      this.report = env.REPORT
    }
    async fetch(request) {
      if (request.url === 'https://fixture.invalid/effects') {
        const sql = this.storage.sql
        return Response.json({
          armed: (await this.storage.getAlarm()) !== null,
          owners: sql.exec('SELECT name FROM object_owner').toArray(),
          prepared: sql.exec('SELECT operation FROM object_prepared').toArray(),
          leases: sql.exec('SELECT scope FROM object_leases').toArray(),
          subscriptions: sql.exec('SELECT scope FROM object_subscriptions').toArray(),
        })
      }
      if (request.url === 'https://fixture.invalid/status') {
        const sql = this.storage.sql
        return Response.json({
          armed: (await this.storage.getAlarm()) !== null,
          pending: sql.exec("SELECT serial, attempt FROM object_outbox WHERE delivered IS NULL ORDER BY serial").toArray(),
        })
      }
      if (request.url !== 'https://edaya.internal/partition') return this.owner.fetch(request)
      const {request: command} = await request.clone().json()
      if (!request.headers.has('x-fixture-request')) {
        await this.report.fetch('https://fixture.invalid/peer')
      }
      if (name === 'School' && command.publish?.id === 'ack-failure') {
        this.storage.sql.exec("CREATE TRIGGER fail_ack BEFORE UPDATE OF delivered ON object_outbox WHEN OLD.event='ack-failure' AND OLD.attempt=1 BEGIN SELECT RAISE(ABORT, 'fixture'); END")
        try {
          return await this.owner.fetch(request)
        } catch {
          // Expose the failed RPC to the caller without forwarding exception details.
          return Response.json(null, {status: 503})
        }
      }
      const response = await this.owner.fetch(request)
      if (name === 'SchoolYear' && command.receive?.stream === 'retry') {
        await this.report.fetch('https://fixture.invalid/receive', {
          method: 'POST', body: JSON.stringify([command.receive.serial, await response.clone().json()]),
        })
      }
      if (name === 'SchoolFinance' && command.invalidate) {
        await this.report.fetch('https://fixture.invalid/invalidate', {
          method: 'POST', body: JSON.stringify(command.invalidate.token),
        })
      }
      return response
    }
    alarm() { return this.owner.alarm() }
  }
  export const Account = watch('Account')
  export const Identifier = watch('Identifier')
  export const SchoolNotifications = watch('SchoolNotifications')
  export const Platform = watch('Platform')
  export const School = watch('School')
  export const SchoolYear = watch('SchoolYear')
  export const SchoolFinance = watch('SchoolFinance')
  export const SchoolAnalytics = watch('SchoolAnalytics')
  export const Conversation = watch('Conversation')
  export const DeliveryLimiter = watch('DeliveryLimiter')
`
let peerCalls = 0
const attempts = []
const revoked = []
const held = Promise.withResolvers()
const release = Promise.withResolvers()
const report = async request => {
  if (new URL(request.url).pathname === '/peer') {
    peerCalls++
  } else if (new URL(request.url).pathname === '/invalidate') {
    revoked.push(await request.json())
    held.resolve()
    await release.promise
  } else {
    attempts.push(await request.json())
  }
  return new Response(null, {status: 204})
}
const options = (flags) =>
  convertV4MiniflareOptions({
    cf: false,
    host: '127.0.0.1',
    workers: [{
      name: cfg.name,
      compatibilityDate: cfg.compatibility_date,
      serviceBindings: { REPORT: report },
      bindings: {
        BETTER_AUTH_SECRET: randomBytes(32).toString('hex'),
        ACCOUNT_SECURITY_KEYS: JSON.stringify({v1: randomBytes(32).toString('base64')}),
        ...cfg.vars, PAUSE_API: 'false', PAUSE_SCHEDULER: 'false', PAUSE_JOBS: 'false', ...flags,
      },
      modules: [
        { type: 'ESModule', path: resolve(build, 'observe.mjs'), contents: observe },
        { type: 'ESModule', path: resolve(build, 'index.js') },
        { type: 'CompiledWasm', path: resolve(build, 'index_bg.wasm') },
      ],
      durableObjects: Object.fromEntries(cfg.durable_objects.bindings.map((b) =>
        [b.name, { className: fixtureClass(b.class_name), useSQLite: true }])),
      outboundService: () => { throw Error('Unexpected external request') },
    }],
  })
const mf = new Miniflare(options(pause))
const url = 'https://edaya.internal/partition'
const call = async (binding, request, status = 200, address = addresses[binding], target = address, version = 1) => {
  const ns = await mf.getDurableObjectNamespace(binding)
  const stub = ns.get(ns.idFromName('v1/' + JSON.stringify(address)))
  const result = await stub.fetch(url, {
    method: 'POST', headers: {'x-fixture-request': '1'}, body: JSON.stringify({version, target, request}),
  })
  const body = await result.text()
  assert.equal(result.status, status, binding + ' ' + JSON.stringify(request) + ' ' + body)
  return JSON.parse(body)
}
const rejectWithoutEffects = async (binding, request) => {
  const ns = await mf.getDurableObjectNamespace(binding)
  const stub = ns.get(ns.idFromName('v1/' + JSON.stringify(addresses[binding])))
  await call(binding, request, 403)
  const effects = await (await stub.fetch('https://fixture.invalid/effects')).json()
  assert.deepEqual(effects, {
    armed: false, owners: [], prepared: [], leases: [], subscriptions: [],
  }, JSON.stringify(request))
  assert.equal(peerCalls, 0)
}
async function checkPrivateTargets() {
  // An Identity participant must be able to receive the leader's decision.
  const owners = [addresses.ACCOUNTS, addresses.IDENTIFIERS]
  const stage = {id: 'tx', owners, deadline: Date.now() + 30000, patch: {reads: [], updates: []}}
  const account = addresses.ACCOUNTS.account
  const wrongAccount = {reads: [], updates: [[['account', account], {id: 'other'}, 0]]}
  for (const invalid of [
    {owners: [addresses.PLATFORM, addresses.ACCOUNTS]},
    {owners: [addresses.ACCOUNTS, addresses.SCHOOLS]},
    {owners: owners.toReversed()},
    {owners: [addresses.ACCOUNTS, addresses.ACCOUNTS]},
    {owners: [addresses.ACCOUNTS, {identifier: ['otp', 'bad']}]},
    {patch: wrongAccount},
    {patch: {reads: [[['account', 'other'], null]], updates: []}},
  ]) {
    await rejectWithoutEffects('ACCOUNTS', {identity: {stage: {...stage, ...invalid}}})
  }
  for (const [lookup, document] of [
    [['account', account], {id: 'other'}],
    [['language', account], {accountId: 'other'}],
    [['terms', account + ':v1'], {accountId: 'other'}],
    [['outbox', 'language:other'], {accountId: account}],
  ]) {
    const write = {reads: [], updates: [[lookup, document, 0]]}
    await rejectWithoutEffects('ACCOUNTS', {identity: {write}})
  }
  const otherLanguage = ['outbox', 'language:other']
  await rejectWithoutEffects('ACCOUNTS', {identity: {read: [otherLanguage, Date.now()]}})
  for (const patch of [
    {reads: [[otherLanguage, null]], updates: []},
    {reads: [], updates: [[otherLanguage, null, 0]]},
  ]) {
    await rejectWithoutEffects('ACCOUNTS', {identity: {write: patch}})
    await rejectWithoutEffects('ACCOUNTS', {identity: {stage: {...stage, patch}}})
  }
  await rejectWithoutEffects('ACCOUNTS', {identity: {session: [{sub: 'other'}, Date.now()]}})
  await rejectWithoutEffects('IDENTIFIERS', {identity: {sessionRows: 'digest'}})
  for (const binding of ['ACCOUNTS', 'IDENTIFIERS']) {
    await rejectWithoutEffects(binding, {identity: {claimOtp: ['challenge', 'tx', Date.now()]}})
  }

  // Wrong routes must not even request a policy lease or snapshot.
  const schedule = {
    method: 'POST', path: '/core/commands/generate-school-timetable',
    principal: {subject: 'staff', assurance: 'verified'}, school: 's', year: '2026', body: {},
  }
  const rejectSchedule = (request, commit = null, year = '2026') =>
    rejectWithoutEffects('SCHOOLS', {reserveSchedule: {year, request, commit}})
  const cancel = {...schedule, path: '/core/commands/cancel-lesson-session'}
  await rejectWithoutEffects('SCHOOL_YEARS', {commitTimetable: {request: cancel, revision: [], sessions: []}})
  await rejectSchedule({...schedule, school: 'other'})
  await rejectSchedule({...schedule, year: '2025'})
  await rejectSchedule({...schedule, year: null}, null, '')
  await rejectSchedule({...schedule, path: '/core/commands/create-schedule'})
  await rejectSchedule(cancel, [[], []])
  const wrongYear = {...schedule, year: null, body: {academicYearId: '2025'}}
  for (const request of [
    wrongYear,
    {...wrongYear, body: {...wrongYear.body, classGroupIds: ['a']}},
    {...schedule, path: '/core/commands/generate-class-group-timetable',
      body: {...wrongYear.body, classGroupId: 'a'}},
  ]) {
    await rejectSchedule(request)
    await rejectSchedule(request, [[], []])
    await rejectWithoutEffects('SCHOOL_YEARS', {execute: request})
    await rejectWithoutEffects('SCHOOL_YEARS', {commitTimetable: {request, revision: [], sessions: []}})
  }
  await rejectWithoutEffects('SCHOOL_YEARS', {execute: {...schedule, school: 'other'}})
  await rejectWithoutEffects('SCHOOL_YEARS', {prime: {
    year: '2025', classes: 0, periods: 0, teachers: 0, offerings: 0,
  }})
  const thread = {...schedule, path: '/core/queries/get-conversation', body: {conversationId: 'c'}}
  for (const request of [schedule, {...thread, school: 'other'}]) {
    await rejectWithoutEffects('SCHOOL_NOTIFICATIONS', {authorizeThread: {request, recover: true}})
  }
  console.log('Invalid Identity, annual and conversation requests left no owner, alarm, prepared row or lease')

  // The same participants can still prepare, replay and complete valid work.
  const language = ['language', account]
  const update = {accountId: account, locale: 'fr', version: 1}
  const ownLanguage = ['outbox', 'language:' + account]
  const event = ['outbox', 'event:opaque']
  const document = {id: event[1], resourceId: account, actorId: 'operator', reason: 'test', createdAt: new Date().toISOString()}
  const patch = {
    reads: [[language, null], [ownLanguage, null], [event, null]],
    updates: [[language, update, 0], [ownLanguage, update, 0], [event, document, 0]],
  }
  const tx = {identity: {stage: {...stage, patch}}}
  assert.deepEqual(await call('ACCOUNTS', tx), {value: true})
  await call('ACCOUNTS', {identity: {read: [['account', 'other'], Date.now()]}}, 403)
  assert.deepEqual(await call('ACCOUNTS', tx), {value: true})
  assert.deepEqual(await call('IDENTIFIERS', {identity: {stage}}), {value: true})
  assert.deepEqual(await call('ACCOUNTS', {identity: {finish: ['tx', true]}}), {value: true})
  assert.deepEqual(await call('ACCOUNTS', {identity: {confirmed: 'tx'}}), {value: true})
  assert.deepEqual(await call('IDENTIFIERS', {identity: {stage}}), {value: false})
  assert.deepEqual(await call('ACCOUNTS', {identity: {read: [language, Date.now()]}}), {value: update})
  assert.deepEqual(await call('ACCOUNTS', {identity: {write: patch}}), {value: false})
  const ack = {identity: {write: {
    reads: [[ownLanguage, update], [event, document]],
    updates: [[ownLanguage, null, 0], [event, null, 0]],
  }}}
  assert.deepEqual(await call('ACCOUNTS', ack), {value: true})
  assert.deepEqual(await call('ACCOUNTS', ack), {value: false})
  assert.equal(peerCalls, 1, 'Only the valid decision reached a peer')
}
const schoolStatus = async () => {
  const ns = await mf.getDurableObjectNamespace('SCHOOLS')
  const stub = ns.get(ns.idFromName('v1/' + JSON.stringify(addresses.SCHOOLS)))
  return (await stub.fetch('https://fixture.invalid/status')).json()
}
const scope = { scope: 'staff', epoch: 1, operation: 'access-change' }
const check = { check: { scope: 'staff', epoch: 0 } }
const other = { schoolYear: ['s', '2025'] }
const publish = {
  destination: addresses.SCHOOL_YEARS,
  id: 'origin-event', stream: 'enrollments', correlation: 'placement', payload: { s1: { class: 'a' } },
}
const view = { view: { source: addresses.SCHOOLS, stream: 'enrollments', resource: 's1' } }
try {
  const paused = await mf.getWorker(cfg.name)
  assert.equal((await paused.fetch('https://api.example/reference')).status, 200)
  for (const path of ['/core/authorization/profiles', '/auth/edaya/terms', '/reference/']) {
    assert.equal((await paused.fetch('https://api.example' + path)).status, 503)
  }
  for (const path of ['/reference', '/auth/edaya/methods', '/.well-known/jwks.json',
    '/core/commands/register-student', '/auth/edaya/session', '/auth/edaya/otp/start']) {
    assert.equal((await paused.fetch('https://api.example' + path, {method:'POST'})).status, 503)
  }
  await paused.scheduled({ cron: '* * * * *' })
  // The first request must never claim a new object for the ticket's target.
  for (const action of ['invalidate', 'drain']) {
    const fresh = { schoolNotifications: action }
    const ticket = {
      source: addresses.SCHOOLS, target: addresses.SCHOOL_NOTIFICATIONS,
      scope: 'school', token: 1, until: Date.now() + 300_000,
    }
    await call('SCHOOL_NOTIFICATIONS', { [action]: {
      ...ticket, source: addresses.SCHOOL_ANALYTICS,
    } }, 403)
    await call('SCHOOL_NOTIFICATIONS', { [action]: ticket }, 403, fresh)
    await call('SCHOOL_NOTIFICATIONS', check, 200, fresh)
  }
  await checkPrivateTargets()
  const previousCalls = peerCalls
  for (const binding of Object.keys(addresses)) {
    await call(binding,check)
    await call(binding,{fence:scope})
    await call(binding,check,403)
    await call(binding,{release:{...scope,operation:'old'}},403)
    await call(binding,{release:scope})
    await call(binding,check)
  }
  const quota={deliveryLimiter:['email','primary']}
  const reserve=quotaId=>call('DELIVERY_LIMITERS',{quota:quotaId},200,quota)
  const starts=await Promise.all(['otp','admin','school'].map(reserve))
  const ordered=starts.toSorted((a,b)=>a-b)
  const interval=Math.ceil(1000/Number(cfg.vars.EDAYA_EMAIL_PER_SECOND ?? 10))
  assert.ok(ordered[1]-ordered[0]>=interval && ordered[2]-ordered[1]>=interval)
  assert.equal(await reserve('school'),starts[2])
  await call('SCHOOL_YEARS',{fence:{...scope,epoch:2}})
  await call('SCHOOL_YEARS',check,200,other)
  await call('SCHOOL_YEARS',check,403,other,addresses.SCHOOL_YEARS)
  await call('SCHOOL_YEARS',check,403,other,other,2)
  // Both addresses in a nested event must match the route before any alarm is armed.
  const rows = {
    ...publish, version: 1, source: addresses.SCHOOL_NOTIFICATIONS, destination: addresses.SCHOOLS,
    stream: '_rows', generation: 1, serial: 1, payload: [],
  }
  for (const invalid of [
    { version: 2 }, { destination: addresses.SCHOOL_YEARS }, { source: addresses.SCHOOL_ANALYTICS },
    { stream: '_decision', id: 'txn/x/1', payload: false },
  ]) {
    await call('SCHOOLS', { receive: { ...rows, ...invalid } }, 403)
    assert.deepEqual(await schoolStatus(), { armed: false, pending: [] })
  }
  await call('SCHOOLS', {publish}, 403, addresses.SCHOOLS, addresses.SCHOOLS, 2)
  await call('SCHOOLS', {publish}, 403, addresses.SCHOOLS, {school:'other'})
  await call('SCHOOLS', 'wakeBilling', 403)
  await call('SCHOOLS', 'candidates', 403)
  await call('ACCOUNTS', 'candidates', 403, addresses.ACCOUNTS, addresses.ACCOUNTS, 2)
  await call('ACCOUNTS', 'candidates', 403, addresses.ACCOUNTS, {account: 'other'})
  await call('SCHOOLS',{publish:{...publish,destination:{schoolYear:['other','2026']}}},403)
  assert.deepEqual(await schoolStatus(), { armed: false, pending: [] })
  assert.equal(peerCalls, previousCalls)
  console.log('Invalid version, target and owner rejected, no alarm, pending publication or peer call')
  await call('SCHOOLS',{publish})
  await call('SCHOOL_YEARS',view,403)
  await mf.setOptions(options({}))
  const worker = await mf.getWorker(cfg.name)
  assert.equal((await worker.fetch('https://api.example/reference')).status,200)
  assert.equal((await worker.fetch(url,{method:'POST',body:'{}'})).status,404)
  await call('SCHOOL_YEARS',check,403)
  await call('SCHOOL_YEARS',{release:{...scope,epoch:2}})
  // No scheduled tick or second write. The pre-armed alarm must recover.
  const ns=await mf.getDurableObjectNamespace('SCHOOL_YEARS')
  const stub=ns.get(ns.idFromName('v1/'+JSON.stringify(addresses.SCHOOL_YEARS)))
  let delivered=false
  // The alarm may run while setOptions is still reloading the paused worker.
  // In that case the next wake is the scheduler's 60 s pause interval.
  const deadline=Date.now()+75000
  while (Date.now()<deadline){
    const result=await stub.fetch(url,{method:'POST',body:JSON.stringify({version:1,target:addresses.SCHOOL_YEARS,request:view})})
    if(result.status===200){
      assert.deepEqual(await result.json(),{class:'a'})
      delivered=true
      break
    }
    assert.equal(result.status,403)
    await delay(100)
  }
  assert.ok(delivered,'Pending alarm did not recover after resume')
  await call('SCHOOL_YEARS',view,403,other)
  assert.deepEqual(await call('SCHOOLS',{publish}),{serial:1})
  assert.deepEqual(await call('SCHOOLS',{publish:{...publish,id:'origin-event-2',payload:{s1:null}}}),{serial:2})
  assert.equal(await call('SCHOOL_YEARS',view),null)
  // Renew after the reader invalidates, but before its acknowledgement reaches School.
  const subscribe = {subscribe: {initial: true, scope: 'school', versions: null, target: addresses.SCHOOL_FINANCE}}
  const snapshot = () => call('SCHOOLS', subscribe)
  const first = await snapshot()
  const language = (serial, locale) => ({receive: {
    ...rows, id: 'language-' + serial, serial,
    payload: [['account_languages', null, ['fixture-1', locale, serial]]],
  }})
  const update = language(1, 'fr')
  const later = language(2, 'en')
  assert.deepEqual(await call('SCHOOLS', later), {gap: 1})
  const projecting = call('SCHOOLS', update)
  let renewed
  try {
    await Promise.race([held.promise, projecting.then(() => { throw Error('Missing invalidation') }),
      delay(10000, null, {ref: false}).then(() => { throw Error('Invalidation timeout') })])
    renewed = await snapshot()
    assert.ok(renewed.ticket.token > first.ticket.token)
    assert.deepEqual(renewed.payload.tables.account_languages, [])
  } finally {
    release.resolve()
  }
  assert.equal(await projecting, 'applied')
  assert.deepEqual(revoked, [first.ticket.token, renewed.ticket.token])
  assert.deepEqual((await snapshot()).payload.tables.account_languages, [[1, 'fixture-1', 'fr', 1]])
  assert.equal(await call('SCHOOLS', later), 'applied')
  assert.equal(await call('SCHOOLS', update), 'duplicate')
  assert.deepEqual((await snapshot()).payload.tables.account_languages, [[1, 'fixture-1', 'en', 2]])
  console.log('Gap, guarded replay after lease renewal, duplicate preserved revision 2')
  const retry = { ...publish, stream: 'retry', id: 'ack-failure' }
  const retryView = {view: {...view.view, stream: 'retry'}}
  await call('SCHOOLS', {publish: retry}, 503)
  assert.deepEqual(await call('SCHOOL_YEARS', retryView), {class: 'a'})
  const next = {...retry, id: 'after-failure', payload: {s1: {class: 'b'}}}
  assert.deepEqual(await call('SCHOOLS', {publish: next}), {serial: 2})
  assert.deepEqual(await schoolStatus(), {
    armed: true, pending: [{serial: 1, attempt: 1}, {serial: 2, attempt: 0}],
  })
  await mf.setOptions(options({ RESTART: 'true' }))
  // No second caller drives delivery. Wait for the 30-second claim to expire.
  const recovery = Date.now() + 60_000
  while ((await schoolStatus()).pending.length && Date.now() < recovery) await delay(250)
  assert.deepEqual((await schoolStatus()).pending, [])
  assert.deepEqual(attempts, [[1, 'applied'], [1, 'duplicate'], [2, 'applied']])
  assert.deepEqual(await call('SCHOOL_YEARS', retryView), {class: 'b'})
  console.log('Failed acknowledgement, restart, pending 2 -> 0, deliveries', attempts)
  console.log('All ten classes passed isolation, private RPC, pause, replay and alarm checks')
} finally {
  await mf.dispose()
}
