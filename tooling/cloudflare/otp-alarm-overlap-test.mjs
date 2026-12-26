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
    async alarm() {
      await this.owner.alarm()
      if (this.repairLeader) await this.control('alarm')
    }
    async fetch(req) {
      const {request} = await req.clone().json()
      // Initial reads precede delivery. A single-owner write records its result.
      const stage = request.identity?.read ? 'storage' : request.identity?.write ? 'recording' : null
      if (stage && (await this.control(stage)).status === 503) {
        return new Response('private storage error', {status:503})
      }
      if (request.identity?.claimOtp && (await this.control('claim')).status === 503) {
        const claimed = await this.owner.fetch(req)
        if (!claimed.ok) throw Error('Claim did not commit')
        return new Response(null, {status:503})
      }
      if (request.receive?.stream === '_decision') {
        await this.control('decision')
        if ((await this.control('drop')).status === 200) {
          const applied = await this.owner.fetch(req)
          if (!applied.ok) throw Error('Peer did not apply decision')
          this.dropped = request.receive.id
          return new Response(null, {status:503})
        }
        if (this.dropped && this.dropped === request.receive.id) {
          const ack = await this.owner.fetch(req)
          if (ack.ok) await this.control('repaired')
          return ack
        }
      }
      if (request.identity?.finish && (await this.control('leader')).status === 200) {
        this.repairLeader = true
      }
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
let first, second, peerRetried, releaseAck, leaderFinished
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
    case '/leader': return new Response(null, {status:failure === 'drop' ? 200 : 204})
    case '/drop':
      if (failure !== 'drop') break
      failure = undefined
      return new Response(null, {status:200})
    case '/repaired':
      peerRetried.resolve()
      await bounded(releaseAck.promise)
      break
    case '/alarm':
      if (releaseAck?.released) leaderFinished.resolve()
      break
    case '/controls': return Response.json({subjects:[], offset})
    case '/code':
      sent.push(await req.json())
      return Response.json({
        error:'private provider response', url:req.url, request:sent.at(-1),
        token:'private token', accountId:'private account', deviceId:'private device'
      }, {status: {provider_rejected:422, provider_rate_limited:429, provider_uncertain:503}[failure] ?? 200})
    case '/storage':
    case '/claim':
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
const keys = {
  EDAYA_SIGNING_KEY:generateKeyPairSync('ec',{namedCurve:'P-256'}).privateKey.export({format:'der',type:'pkcs8'}).toString('base64url'),
  BETTER_AUTH_SECRET: randomBytes(32).toString('hex'),
  ACCOUNT_SECURITY_KEYS:JSON.stringify({v1:randomBytes(32).toString('base64')}),
}
let generation = 0
const options = terms => convertV4MiniflareOptions({
  cf:false, host:'127.0.0.1', handleStructuredLogs:({message})=>logs.push(message),
  workers:[{
    name:cfg.name, compatibilityDate:cfg.compatibility_date,
    bindings:{
      ...cfg.vars, PAUSE_API:'false', PAUSE_JOBS:'false', PAUSE_SCHEDULER:'false',
      EDAYA_PUBLIC_ORIGIN:'http://127.0.0.1:9999',
      ...keys, GENERATION:String(++generation),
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
  if (recording || stage === 'provider_uncertain') await mf.setOptions(options('off'))
  const prior = await otp(action, body)
  assert.equal(prior.delivery, 'uncertain')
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
async function dropReply(action, request) {
  const body = request ?? (action === 'start' ? start() : resend((await otp('start', start())).challenge))
  const count = sent.length
  offset += 61000
  peerRetried = Promise.withResolvers()
  releaseAck = Promise.withResolvers()
  leaderFinished = Promise.withResolvers()
  failure = 'drop'
  assert.deepEqual(await otp(action, body, 503), {
    code:'authentication_unavailable', message:'authentication unavailable'
  })
  expectedLogs.push('outbox.failure operation=identity_finish stage=peer_refused',
    'otp.failure operation='+action+' stage=storage')
  await Promise.race([peerRetried.promise, delay(10000, null, {ref:false}).then(() => {
    throw Error('Missing alarm redelivery')
  })])
  // The peer has applied the decision but the leader has not recorded its reply.
  try {
    assert.equal((await otp(action, body, 503)).code, 'authentication_unavailable')
    expectedLogs.push('otp.failure operation='+action+' stage=storage')
    assert.equal(sent.length, count)
  } finally {
    releaseAck.released = true
    releaseAck.resolve()
  }
  await bounded(leaderFinished.promise)
  await mf.setOptions(options('off'))
  return {body, count}
}
async function lostReply(action) {
  const {body, count} = await dropReply(action)
  const attempts = await Promise.all([otp(action, body), otp(action, body)])
  const recovered = await otp(action, body)
  console.log(action, 'lost acknowledgment 503, alarm, restart, replay', recovered.delivery, 'sends', sent.length-count)
  assert.equal(recovered.delivery, 'accepted')
  assert.equal(sent.length, count+1)
  assert.ok(attempts.every(r => r.challenge === recovered.challenge && ['uncertain','accepted'].includes(r.delivery)))
  assert.equal(sent.at(-1).challenge, recovered.challenge)
  const conflict = action === 'start' ? {...start(), requestId:body.requestId} : {...body, challenge:randomUUID()}
  assert.equal((await otp(action, conflict, 409)).code, 'request_conflict')
  assert.equal((await otp('resend', resend(recovered.challenge), 429)).code, 'resend_too_soon')
  if (action === 'resend') {
    assert.equal((await otp('verify', {challenge:body.challenge, code:sent.at(-2).code}, 400)).code, 'invalid_code')
  }
  assert.equal((await otp('verify', {challenge:recovered.challenge, code:sent.at(-1).code})).state, 'registration_required')
  assert.equal(sent.length, count+1)
}
const wrongCodeFor = delivery => delivery.code === '000000' ? '111111' : '000000'
async function attemptLimit() {
  const initial = await otp('start', start())
  const wrong = wrongCodeFor(sent.at(-1))
  for (let i=0; i<4; i++) {
    assert.equal((await otp('verify', {challenge:initial.challenge,code:wrong}, 400)).code, 'invalid_code')
  }
  const retry = resend(initial.challenge)
  const {body, count} = await dropReply('resend', retry)
  const {challenge} = await otp('resend', body)
  const code = wrongCodeFor(sent.at(-1))
  assert.equal((await otp('verify', {challenge,code}, 429)).code, 'attempts_exhausted')
  assert.equal((await otp('resend', body)).lifecycle, 'exhausted')
  assert.equal(sent.length, count+1)
}
async function lostClaim() {
  const body = start()
  const count = sent.length
  failure = 'claim'
  assert.equal((await otp('start', body, 503)).code, 'authentication_unavailable')
  expectedLogs.push('otp.failure operation=start stage=storage')
  failure = undefined
  await mf.setOptions(options('off'))
  const prior = await otp('start', body)
  assert.equal(prior.delivery, 'uncertain')
  assert.equal(sent.length, count)
  offset += 61000
  const replacement = await otp('resend', resend(prior.challenge))
  assert.equal(replacement.delivery, 'accepted')
  assert.equal(sent.length, count+1)
}
async function expiredReply() {
  const {body, count} = await dropReply('start')
  offset += 301000
  const expired = await otp('start', body)
  assert.equal(expired.lifecycle, 'expired')
  assert.equal(sent.length, count)
  const replacement = await otp('resend', resend(expired.challenge))
  assert.equal(replacement.delivery, 'accepted')
  assert.equal((await otp('start', body)).lifecycle, 'superseded')
  assert.equal(sent.length, count+1)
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
    await lostReply(action)
    await storageFailure(action)
    for (const stage of ['pacing', 'provider_rejected', 'provider_rate_limited', 'provider_uncertain', 'recording']) {
      await deliveryFailure(action, stage)
    }
  }
  await attemptLimit()
  await lostClaim()
  await expiredReply()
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
