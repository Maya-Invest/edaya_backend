// Verify OTP start and resend when the Identifier alarm overlaps Finish decision flushing.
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
  export class Identifier {
    constructor(state, env) {
      this.owner = new worker.Identifier(state, env)
      this.control = path => env.TEST_TRANSPORT.fetch('https://fixture.internal/' + path)
    }
    alarm() { return this.owner.alarm() }
    async fetch(req) {
      const {request} = await req.clone().json()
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
let offset = 0, race = false, decisions = 0, transport = 200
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
      return new Response('private provider response', {status:transport})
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
const mf = new Miniflare(convertV4MiniflareOptions({
  cf:false, host:'127.0.0.1',
  workers:[{
    name:cfg.name, compatibilityDate:cfg.compatibility_date,
    bindings:{
      ...cfg.vars, PAUSE_API:'false', PAUSE_JOBS:'false', PAUSE_SCHEDULER:'false',
      EDAYA_PUBLIC_ORIGIN:'http://127.0.0.1:9999',
      EDAYA_SIGNING_KEY:generateKeyPairSync('ec',{namedCurve:'P-256'}).privateKey.export({format:'der',type:'pkcs8'}).toString('base64url'),
      BETTER_AUTH_SECRET: randomBytes(32).toString('hex'),
      ACCOUNT_SECURITY_KEYS:JSON.stringify({v1:randomBytes(32).toString('base64')}),
      AUTH_TERMS_MODE:'off', ALLOW_PUBLIC_ACCOUNT_REGISTRATION:'true',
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
    outboundService:()=>{throw Error('Unexpected outbound request')},
  }]
}))
const start = () => ({kind:'email',value:'controlled@example.test',requestId:randomUUID()})
const resend = challenge => ({challenge,action:'resend',requestId:randomUUID()})
async function otp(action, body, status = 200) {
  const res = await mf.dispatchFetch('http://127.0.0.1/auth/edaya/otp/'+action,{
    method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify(body)
  })
  const data = await res.json()
  assert.equal(res.status,status,action+' returned '+res.status+' '+(data.code ?? '')+' sends='+sent.length+' decisions='+decisions)
  return data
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
  const replacement = await otp('resend', resend(initial.challenge))
  assert.equal(replacement.delivery, 'accepted')
  assert.ok(decisions >= 2)
  assert.equal(sent.length, 2)

  // 3. Replaying the initial start request stays idempotent without sending again
  race = false
  assert.equal((await otp('start', body)).challenge, initial.challenge)
  assert.equal(sent.length, 2)
  console.log('OTP start and resend alarm overlap checks passed')
} finally {
  await mf.dispose()
}
