// Run exactly the release modules in workerd. Control messages are private
// to the Rust parent, never mounted on the public HTTP listener.
import { createInterface } from 'node:readline'
import { resolve } from 'node:path'
import { queueOptions } from './queues.mjs'
import { Miniflare, Response, convertV4MiniflareOptions } from 'miniflare'

const lines = createInterface({ input: process.stdin })[Symbol.asyncIterator]()
const { config, wasm, bindings, staging, terms } = JSON.parse(
  (await lines.next()).value,
)
const deliveries = new Map()
let sequence = 0
async function outboundService(request) {
  const url = new URL(request.url)
  if (url.hostname === 'edayaplus.com')
    return new Response(terms[url.pathname === '/en/terms/' ? 'en' : 'fr'], {
      headers: { 'content-type': 'text/html' },
    })
  if (
    url.hostname === 'graph.facebook.com' &&
    url.pathname.endsWith('/0000/messages')
  ) {
    const body = await request.json()
    deliveries.set(
      body.to,
      body.template.components.map((c) => c.parameters[0].text),
    )
    return Response.json({ messages: [{ id: 'synthetic-' + ++sequence }] })
  }
  throw Error('External requests disabled')
}
const worker = {
  name: config.name,
  compatibilityDate: config.compatibility_date,
  modules: [
    { type: 'ESModule', path: resolve('.release', config.main) },
    { type: 'CompiledWasm', path: resolve('.release/modules', wasm) },
  ],
  durableObjects: Object.fromEntries(
    config.durable_objects.bindings.map((b) => [
      b.name,
      { className: b.class_name, useSQLite: true },
    ]),
  ),
  ...queueOptions(config),
  r2Buckets: ['FILES'],
  bindings,
  outboundService,
}
const workers = [worker]
// Only the local smoke test may reach v1. The deployed Worker has no
// bindings to these classes, but must keep exporting them after migration.
const retired = staging ? config.migrations[0].new_sqlite_classes : []
for (const className of retired)
  worker.durableObjects['RETIRED_' + className] = { className, useSQLite: true }
if (staging)
  workers.push({
    name: 'seed-cli',
    modules: true,
    script: 'export default {}',
    compatibilityDate: config.compatibility_date,
    serviceBindings: { DEMO: { name: config.name, entrypoint: 'DemoSeed' } },
  })
const mf = new Miniflare(
  convertV4MiniflareOptions({ cf: false, host: '127.0.0.1', workers }),
)
try {
  const local = (await mf.ready).origin
  for (const name of retired) {
    const ns = await mf.getDurableObjectNamespace('RETIRED_' + name)
    const stub = ns.get(ns.idFromName('retired-probe'))
    const res = await stub.fetch('https://edaya.internal/dispatch')
    if (res.status !== 410) throw Error('Expected retired class ' + name)
  }
  console.log(JSON.stringify({ local }))
  const r2 = await mf.getR2Bucket('FILES')
  for await (const line of lines) {
    const { op, key, body } = JSON.parse(line)
    const reply = {}
    if (op === 'put') await r2.put(key, body)
    else if (op === 'delete') await r2.delete(key)
    else if (op === 'size') reply.size = (await r2.head(key))?.size ?? null
    else if (op === 'delivery') reply.codes = deliveries.get(key)
    else {
      let res
      const init = { method: 'POST', body: JSON.stringify(body) }
      if (op === 'demo') {
        const { DEMO } = await mf.getBindings('seed-cli')
        res = await DEMO.fetch('https://edaya.internal/demo', init)
      } else {
        const ns = await mf.getDurableObjectNamespace(op)
        const stub = ns.get(ns.idFromName(key))
        res = await stub.fetch('https://edaya.internal/dispatch', init)
      }
      reply.status = res.status
      reply.data = await res.json()
    }
    console.log(JSON.stringify(reply))
  }
} finally {
  await mf.dispose()
}
