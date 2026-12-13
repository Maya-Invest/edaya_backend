// Only a service binding to DemoSeed can address this entrypoint.
// The default fetch, queue and scheduled handlers stay in the Rust Worker.
import { WorkerEntrypoint } from 'cloudflare:workers'
export { default, Platform, School, Identity } from '../build/index.js'

export class DemoSeed extends WorkerEntrypoint {
  fetch(request) {
    if (request.method !== 'POST' || new URL(request.url).pathname !== '/demo')
      return new Response(null, { status: 404 })
    return this.env.PLATFORM.getByName('platform').fetch(
      'https://edaya.internal/demo',
      { method: 'POST', body: request.body },
    )
  }
}
