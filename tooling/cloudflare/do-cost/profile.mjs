// Loaded only by the loopback benchmark. Count at the receiver so a call
// from one DO to another is visible. Never export SQL, keys or payloads.
import { resolve } from 'node:path'
import { fixtureClass } from '../fixture-classes.mjs'

function instrument(Receiver, name) {
  return class {
    constructor(state, env) {
      const storage = state.storage
      const sql = storage.sql
      const exec = sql.exec.bind(sql)
      const setAlarm = storage.setAlarm.bind(storage)
      this.cursors = []
      this.alarms = 0
      sql.exec = (...args) => {
        const cursor = exec(...args)
        this.cursors.push(cursor)
        return cursor
      }
      storage.setAlarm = (...args) => {
        this.alarms++
        return setAlarm(...args)
      }
      this.receiver = new Receiver(state, env)
      // Anonymous instance tag used only in memory during synthetic signup.
      this.tag = crypto.randomUUID()
      this.domain = name === 'Identifier' ? JSON.parse(state.id.name.slice(3)).identifier[0] : name
      this.report = env.DO_COUNTERS
      this.sql = sql
    }
    async fetch(req) {
      const result = await this.receiver.fetch(req)
      // Read after the Rust driver consumes toArray(). Drain once even
      // when handlers on the same instance overlap.
      let reads = 0, writes = this.alarms
      this.alarms = 0
      for (const cursor of this.cursors.splice(0)) {
        reads += cursor.rowsRead
        writes += cursor.rowsWritten
      }
      await this.report.fetch('https://local.invalid/', {
        method: 'POST',
        body: JSON.stringify({ name, reads, writes, bytes: this.sql.databaseSize, tag: this.tag, domain: this.domain }),
      })
      return result
    }
    // Keep alarm scheduling writes above, but model invocations separately.
    async alarm() {}
  }
}

export function profiler(build, cfg) {
  let counts = {}
  let registration = new Map()
  const exports = cfg.durable_objects.bindings.map(binding => {
    const name = fixtureClass(binding.class_name)
    return `export const ${name} = instrument(worker.${name}, '${name}')`
  })
  return {
    module: {
      type: 'ESModule', path: resolve(build, 'profile.mjs'),
      contents: `import * as worker from './index.js'
        export { default } from './index.js'
        ${instrument.toString()}
        ${exports.join('\n')}`,
    },
    services: {
      async DO_COUNTERS(req) {
        const { name, reads, writes, bytes, tag, domain } = await req.json()
        if (name === 'Identifier' || name === 'Account') registration?.set(tag, { domain, bytes })
        const row = counts[name] ??= { calls: 0, reads: 0, writes: 0, maxBytes: 0 }
        row.calls++
        row.reads += reads
        row.writes += writes
        row.maxBytes = Math.max(row.maxBytes, bytes)
        return new Response(null, { status: 204 })
      },
    },
    finishRegistration() {
      const groups = {}
      for (const {domain, bytes} of registration.values()) {
        const group = groups[domain] ??= { instances: 0, bytes: 0 }
        group.instances++
        group.bytes += bytes
      }
      counts.registration = groups
      registration = null
    },
    take() {
      const snapshot = counts
      counts = {}
      return snapshot
    },
  }
}
