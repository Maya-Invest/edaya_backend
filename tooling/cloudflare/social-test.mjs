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
  export * from './index.js'
  export {default} from './index.js'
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
      const {path,body,school,principal}=await req.json()
      const accepted=await this.state.storage.get('owner')
      if(path==='internal-profile-list'){
        const invited=body.addresses.some(a=>a.value==='invited@example.org')
        return Response.json({invitations: !invited || accepted ? [] : [{
          id:school,schoolName:school,kind:'guardian',status:'pending',expiresAt:'2030-01-01T00:00:00Z',
          inviteeName:'Parent',contactChannel:'email'}]})
      }
      if(path!=='internal-profile-accept'||body.id!==school) return new Response(null,{status:400})
      if(accepted) return new Response(null,{status:accepted===principal.subject ? 200:409})
      await this.state.storage.put('owner',principal.subject)
      return new Response(null,{status:503})
    }
  }
`
const mf = new Miniflare(convertV4MiniflareOptions({cf:false,host:'127.0.0.1',workers:[{
  name:cfg.name,compatibilityDate:cfg.compatibility_date,bindings,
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
}]}))
const deviceKey=randomBytes(32).toString('base64url')
async function post(path,data={},token='',ok=true){
  const res=await mf.dispatchFetch(root+path,{method:'POST',headers:{Origin:origin,'Content-Type':'application/json',
    'X-EDaya-Client':'native',...(token?{Authorization:'Bearer '+token}:{})},body:JSON.stringify({application:'guardian',deviceKey,...data})})
  const body=await res.json()
  assert.equal(res.ok,ok,path+' '+res.status+' '+(body.code??body.state))
  return body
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
  const flow=await begin('google')
  assert.equal(await contact(flow.transaction,'invited@example.org'),'registration_required')
  const {token,user}=await post('registration/complete',flow)
  const page=await post('resume',flow,token)
  assert.equal(page.invitations.length,2)
  const selected={...flow,invitationId:'school-b'}
  await post('school',selected,token,false)
  assert.equal((await post('resume',flow,token)).selected,'school-b')
  await post('school',{...flow,invitationId:'school-a'},token,false)
  await post('school',selected,token)
  await post('school',selected,token)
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
  const browser=async(path,data,cookie='')=>mf.dispatchFetch(root+path,{method:'POST',
    headers:{Origin:origin,'Content-Type':'application/json',Cookie:cookie},
    body:JSON.stringify({application:'guardian',...data})})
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
