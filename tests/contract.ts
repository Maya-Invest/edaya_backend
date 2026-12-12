import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import Ajv from 'ajv'
import addFormats from 'ajv-formats'

// Standalone nullable dates have no type constraint. Share an empty schema
// so the parent of a nullable reference can still recognize the marker.
const nullableMarker = Object.freeze({})
// Translate the OpenAPI 3.0 numeric bounds and nullable extension into JSON Schema.
function openapi(_key: string, schema: any) {
  if (!schema || typeof schema !== 'object' || Array.isArray(schema))
    return schema
  // The generator writes Zod nullable references as allOf: [$ref, {nullable:true}].
  // JSON.parse visits the marker first. Preserve it until the parent can use it.
  if (schema.nullable === true && Object.keys(schema).length === 1)
    return nullableMarker
  if (
    schema.allOf?.length === 2 &&
    schema.allOf[0]?.$ref &&
    schema.allOf[1] === nullableMarker
  ) {
    schema.anyOf = [schema.allOf[0], { type: 'null' }]
    delete schema.allOf
  }
  for (const bound of ['minimum', 'maximum']) {
    const flag = 'exclusive' + bound[0].toUpperCase() + bound.slice(1)
    if (typeof schema[flag] === 'boolean') {
      if (schema[flag]) {
        schema[flag] = schema[bound]
        delete schema[bound]
      } else delete schema[flag]
    }
  }
  if (schema.nullable === true) {
    if (Array.isArray(schema.enum)) schema.enum.push(null)
    if (!schema.type) delete schema.nullable
  }
  return schema
}

export function contractProxy(port = 0) {
  let target: URL | undefined
  const assets = new Map<string, string>()
  const spec = JSON.parse(
    readFileSync('compatibility/openapi.json', 'utf8'),
    openapi,
  )
  const ajv = addFormats(
    new Ajv({ strict: false, allErrors: true, validateSchema: false }),
  )
  ajv.addSchema(spec, 'urn:edaya:baseline')
  const guardian = ajv.getSchema(
    'urn:edaya:baseline#/components/schemas/GuardianProfileResponse',
  )!
  assert.ok(guardian({ guardian: null, links: [] }))
  assert.ok(!guardian({ guardian: {}, links: [] }))
  assert.ok(!guardian({ links: [] }))
  const hits = new Set<string>()
  const expectedErrors = new Map<string, { code: string; status: number }>()
  for (const entry of Object.values(
    JSON.parse(readFileSync('compatibility/operation-review.json', 'utf8')),
  ) as any[]) {
    if (entry.classification === 'expected-rejection')
      for (const key of entry.operations) expectedErrors.set(key, entry)
  }
  const failures: string[] = []
  const paths = Object.keys(spec.paths)
  const dynamic = paths
    .filter((p) => p.includes('{'))
    .map((p) => [p, p.split('/')] as const)
  function contractPath(path: string) {
    if (spec.paths[path]) return path
    const parts = path.split('/')
    return dynamic.find(
      ([, segments]) =>
        segments.length === parts.length &&
        segments.every((s, i) => s.startsWith('{') || parts[i] === s),
    )?.[0]
  }
  const server = Bun.serve({
    hostname: '127.0.0.1',
    port,
    async fetch(req) {
      if (!target) return new Response(null, { status: 503 })
      const url = new URL(req.url)
      if (
        assets.size &&
        !url.pathname.startsWith('/core/') &&
        !url.pathname.startsWith('/public/') &&
        !url.pathname.startsWith('/auth/')
      ) {
        const file = assets.get(url.pathname) ?? assets.get('/200.html')
        return new Response(Bun.file(file!), {
          headers: { 'Cache-Control': 'no-store' },
        })
      }
      const method = req.method.toLowerCase()
      const headers = new Headers(req.headers)
      headers.delete('host')
      headers.set('accept-encoding', 'identity')
      const res = await fetch(new URL(url.pathname + url.search, target), {
        method: req.method,
        headers,
        body:
          method === 'get' || method === 'head'
            ? undefined
            : await req.arrayBuffer(),
        redirect: 'manual',
      })
      const path = contractPath(url.pathname)
      if (!path || !spec.paths[path][method]) {
        failures.push('Unknown operation ' + req.method + ' ' + url.pathname)
        return res
      }
      const key = req.method + ' ' + path
      const denied = expectedErrors.get(key)
      if (
        denied &&
        res.status === denied.status &&
        (await res.clone().json()).code === denied.code
      )
        expectedErrors.delete(key)
      if (
        res.ok ||
        (res.status === 302 && path === '/core/files/{attachmentId}/content')
      )
        hits.add(key)
      if (
        path === '/core/files/memory/{storageKey}' &&
        ((res.status === 204 && method === 'put') ||
          (res.status === 200 && method === 'get'))
      )
        return res
      if (res.status === 302 && path === '/core/files/{attachmentId}/content') {
        if (
          !res.headers
            .get('location')
            ?.startsWith(server.url.origin + '/core/files/memory/')
        )
          failures.push('Untrusted file redirect')
        return res
      }
      const operation = spec.paths[path][method]
      const schema =
        operation.responses[res.status]?.content?.['application/json']?.schema
      if (!schema && operation.responses[res.status] && !res.ok) return res
      if (!schema) failures.push(key + ' undocumented response ' + res.status)
      else {
        try {
          const pointer = path.replaceAll('~', '~0').replaceAll('/', '~1')
          const validate = ajv.getSchema(
            'urn:edaya:baseline#/paths/' +
              pointer +
              '/' +
              method +
              '/responses/' +
              res.status +
              '/content/application~1json/schema',
          )
          assert.ok(validate, 'missing response schema')
          const payload = await res.clone().json()
          if (!validate(payload))
            failures.push(
              key + ' ' + res.status + ' ' + ajv.errorsText(validate.errors),
            )
        } catch (e) {
          failures.push(key + ' ' + String(e))
        }
      }
      return res
    },
  })
  server.unref()
  return {
    serveApp(directory: string) {
      assets.clear()
      for (const item of readdirSync(directory, {
        recursive: true,
        withFileTypes: true,
      })) {
        if (!item.isFile()) continue
        const file = item.parentPath + '/' + item.name
        assets.set(file.substring(directory.length), file)
      }
      assert.ok(assets.has('/200.html'))
    },
    bind(url: URL) {
      assert.ok(['localhost', '127.0.0.1', '[::1]'].includes(url.hostname))
      target = url
    },
    origin: server.url.origin,
    stop: () => server.stop(true),
    verify() {
      const workflows = JSON.parse(
        readFileSync('compatibility/workflows.json', 'utf8'),
      )
      const expected = new Set(
        Object.values(workflows).flatMap(
          (workflow: any) => workflow.operations,
        ),
      )
      assert.deepEqual(failures, [])
      assert.deepEqual([...expectedErrors.keys()], [])
      assert.deepEqual([...hits].sort(), [...expected].sort())
      console.log(
        'PASS OpenAPI response checks for ' +
          hits.size +
          ' operations exercised successfully, plus negative cases',
      )
    },
  }
}
