import { getPlatformProxy } from 'wrangler'
import { createInterface } from 'node:readline'

for await (const line of createInterface({ input: process.stdin })) {
  const proxy = await getPlatformProxy({
    configPath: 'tooling/cloudflare/wrangler.seed.jsonc',
    remoteBindings: true,
    persist: false,
    envFiles: [],
  })
  try {
    const result = await proxy.env.DEMO.fetch('https://edaya.internal/demo', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: line,
    })
    const body = await result.json().catch(() => ({}))
    console.log(JSON.stringify({ status: result.status, body }))
  } finally {
    await proxy.dispose()
  }
  break
}
