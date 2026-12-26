// Exercise OTP HTTP, real identity owners and a fake provider. Never send externally.
import assert from 'node:assert/strict'
import { generateKeyPairSync, randomBytes, randomUUID } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { Miniflare, convertV4MiniflareOptions } from 'miniflare'
import { fixtureClass } from './fixture-classes.mjs'

const cfg = JSON.parse(readFileSync('apps/cloudflare/wrangler.staging.jsonc'))
const build = process.argv[2] ?? '.local/worker'
const entry = `
  import * as worker from './index.js'
  export * from './index.js'
  export { default } from './index.js'
  export class DeliveryLimiter {
    constructor(state, env) {
      this.owner = new worker.DeliveryLimiter(state, env)
      this.transport = env.TEST_TRANSPORT
    }
    alarm() { return this.owner.alarm() }
    async fetch(req) {
      const result = await this.transport.fetch('https://fixture.internal/pacing')
      return result.status === 503 ? result : this.owner.fetch(req)
    }
  }
  export class Identifier {
    constructor(state, env) {
      this.owner = new worker.Identifier(state, env)
      this.control = path => env.TEST_TRANSPORT.fetch('https://fixture.internal/' + path)
    }
    alarm() { return this.owner.alarm() }
    async fetch(req) {
      const {request} = await req.clone().json()
      // Initial reads precede delivery. A single-owner write records its result.
      const stage = request.identity?.read ? 'storage' : request.identity?.write ? 'recording' : null
      if (stage && (await this.control(stage)).status === 503) {
        return new Response('private storage error', {status:503})
      }
      if (request.receive?.stream === '_decision') await this.control('decision')
      if (request.identity?.finish && (await this.control('race')).status === 200) {
        // Run the scheduled flush while Finish is waiting for its first peer.
        const reply = this.owner.fetch(req)
        await this.control('first')
        const alarm = this.alarm()
        const response = await reply
        await alarm
        return response
      }
      return this.owner.fetch(req)
    }
  }
`
const sent = []
const logs = []
const expectedLogs = []
let failure
let offset = 0, race = false, decisions = 0
let first, second
function overlap() {
  race = true
  decisions = 0
  first = Promise.withResolvers()
  second = Promise.withResolvers()
}
const bounded = promise => Promise.race([promise, delay(3000, null, {ref:false}).then(() => {
  throw Error('Timed out waiting for the overlapping identity flush')
})])
async function TEST_TRANSPORT(req) {
  switch (new URL(req.url).pathname) {
    case '/controls': return Response.json({subjects:[], offset})
    case '/code':
      sent.push(await req.json())
      return Response.json({
        error:'private provider response', url:req.url, request:sent.at(-1),
        token:'private token', accountId:'private account', deviceId:'private device'
      }, {status: {provider_rejected:422, provider_rate_limited:429, provider_uncertain:503}[failure] ?? 200})
    case '/storage':
    case '/recording':
    case '/pacing':
      return new Response(null, {status:new URL(req.url).pathname === '/'+failure ? 503 : 204})
    case '/race': return new Response(null, {status:race ? 200 : 204})
    case '/first': await bounded(first.promise); break
    case '/decision':
      if (race && ++decisions === 1) {
        first.resolve()
        await bounded(second.promise)
      } else if (race && decisions === 2) {
        second.resolve()
        await delay(150)
      }
      break
    default: throw Error('Unexpected fixture request')
  }
  return new Response(null, {status:204})
}
const options = terms => convertV4MiniflareOptions({
  cf:false, host:'127.0.0.1', handleStructuredLogs:({message})=>logs.push(message),
  workers:[{
    name:cfg.name, compatibilityDate:cfg.compatibility_date,
    bindings:{
      ...cfg.vars, PAUSE_API:'false', PAUSE_JOBS:'false', PAUSE_SCHEDULER:'false',
      EDAYA_PUBLIC_ORIGIN:'http://127.0.0.1:9999',
      EDAYA_SIGNING_KEY:generateKeyPairSync('ec',{namedCurve:'P-256'}).privateKey.export({format:'der',type:'pkcs8'}).toString('base64url'),
      BETTER_AUTH_SECRET: randomBytes(32).toString('hex'),
      ACCOUNT_SECURITY_KEYS:JSON.stringify({v1:randomBytes(32).toString('base64')}),
      AUTH_TERMS_MODE:terms, ALLOW_PUBLIC_ACCOUNT_REGISTRATION:'true',
      REQUIRE_PRIVILEGED_TOTP:'false',
    },
    serviceBindings:{TEST_TRANSPORT},
    durableObjects:Object.fromEntries(cfg.durable_objects.bindings.map(b=>
      [b.name,{className:fixtureClass(b.class_name),useSQLite:true}])),
    modules:[
      {type:'ESModule',path:resolve(build,'otp.mjs'),contents:entry},
      {type:'ESModule',path:resolve(build,'index.js')},
      {type:'CompiledWasm',path:resolve(build,'index_bg.wasm')},
    ],
    outboundService:req=>{
      if (terms === 'live' && new URL(req.url).hostname === 'edayaplus.com') {
        return new Response('private terms failure', {status:503})
      }
      throw Error('Unexpected outbound request')
    },
  }]
})
const mf = new Miniflare(options('off'))
const start = () => ({kind:'email',value:randomUUID()+'@example.test',requestId:randomUUID()})
const resend = challenge => ({challenge,action:'resend',requestId:randomUUID()})
async function otp(action, body, status = 200) {
  const res = await mf.dispatchFetch('http://127.0.0.1/auth/edaya/otp/'+action,{
    method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify(body)
  })
  const data = await res.json()
  assert.equal(res.status,status,action+' returned '+res.status+' '+(data.code ?? '')+' sends='+sent.length+' decisions='+decisions)
  if (status === 200 && action !== 'verify') {
    // The response must not reveal account existence or internal failure details.
    assert.deepEqual(Object.keys(data).sort(), [
      'actions', 'alternatives', 'challenge', 'channel', 'delivery', 'expiresAt',
      'lifecycle', 'nextResendAt', 'serverNow', 'state'
    ])
    assert.equal(data.state, 'primary_required')
    assert.equal(data.actions.sms, false)
  }
  return data
}
async function deliveryFailure(action, stage) {
  const body = action === 'start' ? start() : resend((await otp('start', start())).challenge)
  offset += 61000
  const count = sent.length
  failure = stage
  const recording = stage === 'recording'
  const result = await otp(action, body, recording ? 503 : 200)
  failure = undefined
  expectedLogs.push('otp.failure operation='+action+' stage='+stage)
  if (recording) {
    assert.deepEqual(result, {code:'authentication_unavailable', message:'authentication unavailable'})
  } else {
    assert.equal(result.delivery, 'uncertain')
  }

  // Replaying the same request after recovery must not submit another send.
  const prior = await otp(action, body)
  assert.equal(prior.delivery, recording ? 'pending' : 'uncertain')
  assert.equal(prior.challenge, recording ? sent.at(-1).challenge : result.challenge)
  const next = resend(prior.challenge)
  assert.deepEqual(await otp('resend', next, 429), {code:'resend_too_soon', message:'resend too soon'})
  const attempts = count + (stage === 'pacing' ? 0 : 1)
  assert.equal(sent.length, attempts)

  offset += 61000
  const replacement = await otp('resend', next)
  assert.equal(replacement.delivery, 'accepted')
  assert.notEqual(replacement.challenge, prior.challenge)
  assert.equal((await otp('resend', next)).challenge, replacement.challenge)
  assert.equal((await otp('status', {challenge:prior.challenge})).lifecycle, 'superseded')
  if (stage !== 'pacing') {
    assert.equal((await otp('verify', {challenge:prior.challenge,code:sent.at(-2).code}, 400)).code, 'invalid_code')
  }
  const verified = await otp('verify', {challenge:replacement.challenge,code:sent.at(-1).code})
  assert.equal(verified.state, 'registration_required')
  assert.equal(sent.length, attempts + 1)
}
async function storageFailure(action) {
  const body = action === 'start' ? start() : resend((await otp('start', start())).challenge)
  offset += 61000
  const count = sent.length
  failure = 'storage'
  assert.deepEqual(await otp(action, body, 503), {
    code:'authentication_unavailable', message:'authentication unavailable'
  })
  expectedLogs.push('otp.failure operation='+action+' stage=storage')
  assert.equal(sent.length, count)
  failure = undefined
  const recovered = await otp(action, body)
  assert.equal(recovered.delivery, 'accepted')
  assert.equal((await otp(action, body)).challenge, recovered.challenge)
  assert.equal(sent.length, count + 1)
}
async function phoneCooldown() {
  const body = {kind:'phone', value:'+2250100000012', requestId:randomUUID()}
  const count = sent.length
  failure = 'provider_uncertain'
  const initial = await otp('start', body)
  expectedLogs.push('otp.failure operation=start stage=provider_uncertain')
  assert.equal(initial.channel, 'whatsapp')
  assert.equal(initial.delivery, 'uncertain')
  assert.equal((await otp('start', body)).delivery, 'uncertain')
  offset += 61000
  const next = resend(initial.challenge)
  const replacement = await otp('resend', next)
  expectedLogs.push('otp.failure operation=resend stage=provider_uncertain')
  assert.equal(replacement.delivery, 'uncertain')
  assert.equal((await otp('resend', next)).delivery, 'uncertain')
  failure = undefined
  offset += 61000
  assert.equal((await otp('resend', resend(replacement.challenge), 429)).code, 'resend_too_soon')
  assert.equal((await otp('start', {...body, requestId:randomUUID()}, 429)).code, 'resend_too_soon')
  assert.equal(sent.length, count + 2)
  offset += 60000
  const recovered = await otp('resend', resend(replacement.challenge))
  assert.equal(recovered.delivery, 'accepted')
  assert.equal(sent.length, count + 3)

  // Repeat after registration and a fresh cooldown window. Only the challenge and clock change.
  const verified = await otp('verify', {challenge:recovered.challenge, code:sent.at(-1).code})
  assert.equal(verified.state, 'complete')
  offset += 3601000
  failure = 'provider_uncertain'
  const known = await otp('start', {...body, requestId:randomUUID()})
  expectedLogs.push('otp.failure operation=start stage=provider_uncertain')
  failure = undefined
  const publicState = ({challenge, serverNow, nextResendAt, expiresAt, ...rest}) =>
    ({...rest, resendWindow:expiresAt-nextResendAt})
  assert.deepEqual(publicState(known), publicState(initial))
  assert.equal(sent.length, count + 4)
}
try {
  // 1. Overlapping alarm during initial OTP start
  const body = start()
  overlap()
  const initial = await otp('start', body)
  assert.equal(initial.delivery, 'accepted')
  assert.ok(decisions >= 2)
  assert.equal(sent.length, 1)

  // 2. Overlapping alarm during OTP resend after cooldown
  offset += 61000
  overlap()
  const retry = resend(initial.challenge)
  const replacement = await otp('resend', retry)
  assert.equal(replacement.delivery, 'accepted')
  assert.ok(decisions >= 2)
  assert.equal(sent.length, 2)

  // 3. Replay both requests without sending again.
  race = false
  assert.equal((await otp('start', body)).challenge, initial.challenge)
  assert.equal(sent.length, 2)
  assert.equal((await otp('resend', retry)).challenge, replacement.challenge)
  assert.equal(sent.length, 2)
  for (const action of ['start', 'resend']) {
    await storageFailure(action)
    for (const stage of ['pacing', 'provider_rejected', 'provider_rate_limited', 'provider_uncertain', 'recording']) {
      await deliveryFailure(action, stage)
    }
  }
  await phoneCooldown()
  await mf.setOptions(options('live'))
  const count = sent.length
  assert.deepEqual(await otp('start', start(), 503), {code:'terms_unavailable', message:'terms unavailable'})
  expectedLogs.push('otp.failure operation=start stage=terms')
  assert.equal(sent.length, count)
} finally {
  await mf.dispose()
}
// Check every emitted message after disposal, including any unexpected log lines.
assert.ok(logs.every(message => expectedLogs.includes(message)), 'Unexpected Worker log content')
assert.deepEqual(logs, expectedLogs)
console.log('OTP start and resend checks passed')
