// Run after cargo xtask build fixtures. Only the local test process knows the
// signing key. All outbound calls are intercepted by Miniflare.
import assert from 'node:assert/strict'
import { generateKeyPairSync, randomBytes, sign, createHmac } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { Miniflare, Response, convertV4MiniflareOptions } from 'miniflare'
import { fixtureClass } from './fixture-classes.mjs'
import { queueOptions } from './queues.mjs'

const cfg = JSON.parse(readFileSync('apps/cloudflare/wrangler.staging.jsonc'))
const build = resolve('.local/worker')
const origin = 'http://127.0.0.1:9999'
const root = origin + '/auth/edaya/social/'
const { privateKey, publicKey } = generateKeyPairSync('rsa', { modulusLength: 2048 })
const jwk = { ...publicKey.export({ format: 'jwk' }), alg: 'RS256', use: 'sig', kid: 'local' }
const encode = value => Buffer.from(JSON.stringify(value)).toString('base64url')
const now = () => Math.floor(Date.now() / 1000)
function jwt(payload) {
  const data = encode({ alg: 'RS256', kid: jwk.kid }) + '.' + encode({ iat: now(), exp: now()+300, ...payload })
  return data + '.' + sign('sha256', Buffer.from(data), privateKey).toString('base64url')
}
function authenticator(secret) {
  const bits = [...secret].map(c => 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'.indexOf(c).toString(2).padStart(5,'0')).join('')
  const key = Buffer.from(bits.match(/.{8}/g).map(b => parseInt(b,2)))
  const counter = Buffer.alloc(8)
  counter.writeBigUInt64BE(BigInt(Math.floor(now()/30)))
  const mac = createHmac('sha1',key).update(counter).digest()
  return String((mac.readUInt32BE(mac[19]&15)&0x7fffffff)%1000000).padStart(6,'0')
}
async function factor(action,challenge,code,ok=true){
  const res=await mf.dispatchFetch(origin+'/auth/edaya/'+action,{method:'POST',headers:{
    Origin:origin,'Content-Type':'application/json','X-EDaya-Client':'native'},body:JSON.stringify({challenge,code})})
  assert.equal(res.ok,ok,action+' '+res.status)
  return res.json()
}
const apple = 'https://appleid.apple.com'
const google = 'https://accounts.google.com'
const codes = new Map()
let revoked = 0
const privileged = []
const bindings = {
  ...cfg.vars, PAUSE_API: 'false', PAUSE_SCHEDULER: 'false', EDAYA_PUBLIC_ORIGIN: origin, EDAYA_ORIGINS: origin,
  EDAYA_SOCIAL_CLIENTS: JSON.stringify({guardian:{origin,androidPackage:'org.example.guardian',
    apple:{enabled:true,clientId:'web',iosClientId:'ios'},google:{enabled:true,clientId:'google'}}}),
  EDAYA_APPLE_CLIENT_SECRETS: JSON.stringify({web:'secret',ios:'secret'}),
  EDAYA_SIGNING_KEY: generateKeyPairSync('ec',{namedCurve:'P-256'}).privateKey.export({format:'der',type:'pkcs8'}).toString('base64url'),
  ACCOUNT_SECURITY_KEYS: JSON.stringify({v1:randomBytes(32).toString('base64')}),
  BETTER_AUTH_SECRET: randomBytes(32).toString('hex'), EDAYA_INVITATION_SECRET: randomBytes(32).toString('hex'),
  REQUIRE_PRIVILEGED_TOTP:'false', AUTH_TERMS_MODE:'off', PAUSE_JOBS:'true',
}
// Simulate two outstanding invitations and an interruption immediately after
// School commits. Subsequent inbox listings exclude the accepted invitation.
const adapter = `
  import {Account as IdentityAccount} from './index.js'
  export * from './index.js'
  export {default} from './index.js'
  export class Account {
    constructor(state,env){
      this.owner=new IdentityAccount(state,env)
      this.interrupt=env.INTERRUPT_IDENTITY==='true'
    }
    alarm(){return this.owner.alarm()}
    async fetch(req){
      // Interrupt the final Identity commit at its first owner, before staging.
      if(this.interrupt && (await req.clone().json()).request?.identity?.stage){
        return new Response(null,{status:503})
      }
      return this.owner.fetch(req)
    }
  }
  export class Platform {
    async fetch(req) {
      const {path,body}=await req.json()
      if(path === 'internal-locate-invites') return Response.json(body[1] ? [body[1]] : ['school-a','school-b'])
      return Response.json({})
    }
  }
  export class School {
    constructor(state){this.state=state}
    async fetch(req){
      const accepted=await this.state.storage.get('owner')
      if(req.url==='https://fixture.internal/acceptance'){
        return Response.json({owner:accepted,count:await this.state.storage.get('count')??0})
      }
      const {path,body,school,principal}=await req.json()
      if(path==='internal-profile-list'){
        const invited=body.addresses.some(a=>a.value==='invited@example.org' ||
          (school==='school-a' && a.value==='other@example.org'))
        return Response.json({invitations: !invited || accepted ? [] : [{
          id:school,schoolName:school,kind:'guardian',status:'pending',expiresAt:'2030-01-01T00:00:00Z',
          inviteeName:'Parent',contactChannel:'email'}]})
      }
      if(path!=='internal-profile-accept'||body.id!==school) return new Response(null,{status:400})
      if(body.addresses.some(a=>a.value==='other@example.org')) return new Response(null,{status:409})
      if(!body.addresses.some(a=>a.value==='invited@example.org')) return new Response(null,{status:403})
      if(accepted) return new Response(null,{status:accepted===principal.subject ? 200:409})
      const count=await this.state.storage.get('count')??0
      await this.state.storage.put({owner:principal.subject,count:count+1})
      return new Response(null,{status:503})
    }
  }
`
const schoolLogs=[]
const options=(interruptIdentity=false)=>convertV4MiniflareOptions({cf:false,host:'127.0.0.1',
  handleStructuredLogs:({message})=>{
    if(message.startsWith('social.school')) schoolLogs.push(message)
  },workers:[{
  name:cfg.name,compatibilityDate:cfg.compatibility_date,
  bindings:{...bindings,INTERRUPT_IDENTITY:String(interruptIdentity)},
  modules:[{type:'ESModule',path:resolve(build,'social-entry.mjs'),contents:adapter},
    {type:'ESModule',path:resolve(build,'index.js')},{type:'CompiledWasm',path:resolve(build,'index_bg.wasm')}],
  durableObjects:Object.fromEntries(cfg.durable_objects.bindings.map(b=>[b.name,{className:fixtureClass(b.class_name),useSQLite:true}])),
  queueProducers:queueOptions(cfg).queueProducers,r2Buckets:['FILES'],
  serviceBindings:{TEST_TRANSPORT:async req=>{
    if(req.url.endsWith('/controls'))return Response.json({subjects:privileged,offset:0})
    assert.ok(req.url.endsWith('/code'))
    const {challenge,code}=await req.json()
    codes.set(challenge,code)
    return Response.json({})
  }},
  outboundService:async req=>{
    if([apple+'/auth/keys','https://www.googleapis.com/oauth2/v3/certs'].includes(req.url))return Response.json({keys:[jwk]})
    const form=new URLSearchParams(await req.text())
    assert.equal(form.get('client_secret'),'secret')
    if(req.url===apple+'/auth/revoke'){
      assert.equal(form.get('token'),'refresh')
      revoked++
      return new Response(null,{status:200})
    }
    assert.equal(req.url,apple+'/auth/token')
    if(form.get('client_id')==='web')assert.equal(form.get('redirect_uri'),root+'callback/apple')
    return Response.json({id_token:jwt({iss:apple,sub:'apple-user',aud:form.get('client_id'),nonce:form.get('code')}),refresh_token:'refresh'})
  }
}]})
const mf=new Miniflare(options())
async function acceptance(school){
  const ns=await mf.getDurableObjectNamespace('SCHOOLS')
  const stub=ns.get(ns.idFromName('v1/'+JSON.stringify({school})))
  return (await stub.fetch('https://fixture.internal/acceptance')).json()
}
const deviceKey=randomBytes(32).toString('base64url')
const browser=(path,data,cookie='')=>mf.dispatchFetch(root+path,{method:'POST',
  headers:{Origin:origin,'Content-Type':'application/json',Cookie:cookie},
  body:JSON.stringify({application:'guardian',...data})})
function request(path,data,token){
  return mf.dispatchFetch(root+path,{method:'POST',headers:{Origin:origin,'Content-Type':'application/json',
    'X-EDaya-Client':'native',...(token?{Authorization:'Bearer '+token}:{})},body:JSON.stringify({application:'guardian',deviceKey,...data})})
}
async function post(path,data={},token='',ok=true){
  const res=await request(path,data,token)
  const body=await res.json()
  assert.equal(res.ok,ok,path+' '+res.status+' '+(body.code??body.state))
  return body
}
const invalid={code:'invalid_request',message:'invalid request'}
async function select(data,token,status,body){
  await checkReply(await request('school',data,token),status,body)
}
async function checkReply(res,status,body){
  assert.equal(res.status,status)
  assert.equal(res.headers.has('Set-Cookie'),false)
  assert.deepEqual(await res.json(),body)
}
async function refusedInvitation(){
  const start=await browser('start',{provider:'google'})
  const flowCookie=start.headers.get('Set-Cookie').split(';')[0]
  const {transaction,nonce}=await start.json()
  const idToken=jwt({iss:google,sub:'other-user',nonce,aud:'google'})
  await checkReply(await browser('verify',{transaction,platform:'web',idToken},flowCookie),
    200,{state:'contact_verification_required'})
  const contact=await browser('contact/start',{transaction,kind:'email',value:'other@example.org'},flowCookie)
  const {challenge}=await contact.json()
  await checkReply(await browser('contact/verify',{transaction,challenge,code:codes.get(challenge)},flowCookie),
    200,{state:'registration_required'})
  const registered=await browser('registration/complete',{transaction},flowCookie)
  assert.equal(registered.status,200)
  assert.equal('token' in await registered.json(),false)
  const session=registered.headers.get('Set-Cookie').split(';')[0]
  const cookies=flowCookie+'; '+session
  const selection={transaction,invitationId:'school-a'}
  await checkReply(await browser('school',selection,cookies),400,invalid)
  const resumed=await (await browser('resume',{transaction},cookies)).json()
  assert.equal(resumed.state,'school_link_required')
  assert.equal(resumed.selected,'school-a')
  assert.deepEqual(await acceptance('school-a'),{count:0})
  assert.deepEqual(schoolLogs,[])
  return session.split('=')[1]
}
async function begin(provider,token=''){
  const {transaction,nonce}=await post('start',{provider,link:!!token},token)
  await post('resume',{transaction,deviceKey:'x'.repeat(43)},token,false)
  if(provider==='google'){
    const proof=n=>({transaction,platform:'android',idToken:jwt({iss:google,sub:'google-user',aud:'google',nonce:n})})
    await post('verify',proof('wrong'),token,false)
    const result=await post('verify',proof(nonce),token)
    await post('verify',proof(nonce),token,false)
    return {transaction,state:result.state}
  }
  const response=await mf.dispatchFetch(root+'callback/apple',{method:'POST',redirect:'manual',
    headers:{'Content-Type':'application/x-www-form-urlencoded'},body:new URLSearchParams({state:'guardian.'+nonce,code:nonce}).toString()})
  assert.equal(response.status,303)
  const code=new URL(response.headers.get('Location')).searchParams.get('code')
  assert.notEqual(code,nonce)
  const result=await post('verify',{transaction,platform:'android',code},token)
  return {transaction,state:result.state}
}
async function contact(transaction,value){
  const {challenge}=await post('contact/start',{transaction,kind:'email',value})
  // Local email fixtures allow immediate resend.
  const next=await post('contact/start',{transaction,challenge,resend:true})
  assert.notEqual(next.challenge,challenge)
  await post('contact/verify',{transaction,challenge,code:codes.get(challenge)},'',false)
  return (await post('contact/verify',{transaction,challenge:next.challenge,code:codes.get(next.challenge)})).state
}
try {
  const denied=await begin('google')
  assert.equal(await contact(denied.transaction,'unknown@example.org'),'registration_required')
  assert.equal((await post('registration/complete',denied,'',false)).code,'invitation_required')
  await post('cancel',denied)
  await post('resume',denied,'',false)
  const otherToken=await refusedInvitation()
  const flow=await begin('google')
  assert.equal(await contact(flow.transaction,'invited@example.org'),'registration_required')
  const {token,user}=await post('registration/complete',flow)
  const page=await post('resume',flow,token)
  const {invitations,...pending}=page
  assert.equal(invitations.length,2)
  assert.equal(pending.state,'school_link_required')
  await select({...flow,invitationId:'not-in-inbox'},token,400,invalid)
  assert.deepEqual(await acceptance('not-in-inbox'),{count:0})
  assert.deepEqual(await post('resume',flow,token),page)

  // School commits, but its 503 leaves the original choice pending in Identity.
  const selected={...flow,invitationId:'school-b'}
  await select(selected,token,400,invalid)
  await mf.setOptions(options(true))
  const receipt={owner:user.id,count:1}
  assert.deepEqual(schoolLogs,['social.school outcome=indeterminate'])
  assert.deepEqual(await acceptance('school-b'),receipt)
  assert.deepEqual(await post('resume',flow,token),{...pending,selected:'school-b'})
  await checkReply(await request('link',{...flow,confirm:true},token),400,invalid)
  await select(selected,otherToken,401,{code:'reauthentication_required',message:'reauthentication required'})
  await select({...flow,invitationId:'school-a'},token,400,invalid)
  assert.deepEqual(await acceptance('school-a'),{count:0})

  // School acknowledges the replay, then the Identity owner is unavailable.
  await select(selected,token,503,{code:'authentication_unavailable',message:'authentication unavailable'})
  await mf.setOptions(options())
  assert.deepEqual(await acceptance('school-b'),receipt)
  assert.deepEqual(await post('resume',flow,token),{...pending,selected:'school-b'})
  const completed={state:'identity_link_required'}
  await select(selected,token,200,completed)
  await select(selected,token,200,completed)
  assert.deepEqual(await post('resume',flow,token),{...pending,...completed})
  assert.deepEqual(await acceptance('school-b'),receipt)
  assert.deepEqual(schoolLogs,['social.school outcome=indeterminate'])
  await post('link',{...flow,confirm:false},token,false)
  await post('link',{...flow,confirm:true},token)
  const linked=await begin('google')
  assert.equal(linked.state,'linked_login')
  assert.equal((await post('login',linked)).user.id,user.id)
  const profile=await begin('apple',token)
  await post('link',{...profile,confirm:true},token)
  const returning=await begin('apple')
  const session=await post('login',returning)
  assert.equal(session.user.id,user.id)
  await post('unlink',{provider:'apple'},session.token)
  assert.equal(revoked,1)
  const relink=await begin('apple')
  assert.equal(await contact(relink.transaction,'invited@example.org'),'account_verified')
  const again=await post('login',relink)
  await post('link',{...relink,confirm:true},again.token)
  const event={payload:jwt({iss:apple,aud:'ios',jti:'notification',events:JSON.stringify({type:'consent-revoked',sub:'apple-user',event_time:now()})})}
  await post('apple/events?application=guardian',{payload:event.payload+'x'},'',false)
  for(let i=0;i<2;i++)await post('apple/events?application=guardian',event)
  assert.equal((await begin('apple')).state,'contact_verification_required')
  const start=await browser('start',{provider:'google'})
  const cookie=start.headers.get('Set-Cookie').split(';')[0]
  const {transaction,nonce}=await start.json()
  const verify={transaction,platform:'web',idToken:jwt({iss:google,sub:'google-user',nonce,aud:'google'})}
  assert.equal((await browser('verify',verify)).ok,false)
  assert.equal((await (await browser('verify',verify,cookie)).json()).state,'linked_login')
  privileged.push(user.id)
  const enrollment=await (await browser('login',{transaction},cookie)).json()
  assert.equal(enrollment.state,'enrollment_required')
  assert.equal(enrollment.token,undefined)
  assert.equal(enrollment.recoveryEligible,false)
  const resume=await (await browser('resume',{transaction},cookie)).json()
  assert.equal(resume.challenge,enrollment.challenge)
  assert.equal(resume.returning,true)
  await browser('cancel',{transaction},cookie)
  const ios=await post('start',{provider:'apple'})
  assert.equal((await post('verify',{transaction:ios.transaction,code:ios.nonce,platform:'ios'})).state,'contact_verification_required')
  const setupFlow=await begin('google')
  const setup=await post('login',setupFlow)
  const {secret}=await factor('totp/enroll',setup.challenge)
  const confirmed=await factor('totp/confirm',setup.challenge,authenticator(secret))
  assert.equal(confirmed.user.id,user.id)
  const next=await post('login',await begin('google'))
  assert.equal(next.state,'totp_required')
  assert.equal(next.recoveryEligible,false)
  assert.equal(next.token,undefined)
  await factor('recovery',next.challenge,confirmed.recoveryCodes[0],false)
  assert.equal(await contact(ios.transaction,'invited@example.org'),'account_verified')
  const eligible=await post('login',ios)
  assert.equal(eligible.recoveryEligible,true)
  const replacement=await factor('recovery',eligible.challenge,confirmed.recoveryCodes[0])
  const resumed=await post('resume',ios)
  assert.equal(resumed.state,'enrollment_required')
  assert.equal(resumed.challenge,replacement.challenge)
  console.log('Guardian social HTTP tests passed')
} finally {
  await mf.dispose()
}
