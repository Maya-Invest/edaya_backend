// Run the compiled Rust classes in workerd with SQLite and synthetic data.
import { fixtureClass } from './fixture-classes.mjs'
import assert from 'node:assert/strict'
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
const options = (flags) =>
  convertV4MiniflareOptions({
    cf: false,
    host: '127.0.0.1',
    workers: [{
      name: cfg.name,
      compatibilityDate: cfg.compatibility_date,
      bindings: { ...cfg.vars, PAUSE_API: 'false', PAUSE_SCHEDULER: 'false', PAUSE_JOBS: 'false', ...flags },
      modules: [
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
    method: 'POST', body: JSON.stringify({version, target, request}),
  })
  const body = await result.text()
  assert.equal(result.status, status, binding + ' ' + JSON.stringify(request) + ' ' + body)
  return JSON.parse(body)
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
  await call('SCHOOLS',{publish:{...publish,destination:{schoolYear:['other','2026']}}},403)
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
  console.log('All ten classes passed isolation, private RPC, pause, replay and alarm checks')
} finally {
  await mf.dispose()
}
