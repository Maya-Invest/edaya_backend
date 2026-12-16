// Only a service binding to DemoSeed can address this entrypoint.
// The default fetch, queue and scheduled handlers stay in the Rust Worker.
import { DurableObject, WorkerEntrypoint } from 'cloudflare:workers'
export { default, Platform as PlatformV2, Account, Identifier, School as SchoolV2, SchoolYear, SchoolFinance, SchoolNotifications, SchoolAnalytics, Conversation, DeliveryLimiter } from '../build/index.js'

// Preserve all three v1 namespaces. No live binding points to them, and
// alarms left by the old deployment must never deliver into the new dataset.
class Retired extends DurableObject {
  fetch() { return new Response(null, { status: 410 }) }
  alarm() {}
}
export class Platform extends Retired {}
export class School extends Retired {}
export class Identity extends Retired {}

export class DemoSeed extends WorkerEntrypoint {
  fetch(request) {
    if (request.method !== 'POST' || new URL(request.url).pathname !== '/demo')
      return new Response(null, { status: 404 })
    return this.env.PLATFORM.getByName('v1/"platform"').fetch(
      'https://edaya.internal/demo',
      { method: 'POST', body: request.body },
    )
  }
}
