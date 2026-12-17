// Test-only entry point. Each invocation gets a fresh SQLite-backed object.
// Scenario code and assertions run in Wasm, including service and repository calls.
import { Cases } from './index.js'

function databaseFactory(ctx) {
  let next = 0
  const sql = ctx.storage.sql
  const allocated = new Set()
  return () => {
    const prefix = 'fixture' + (++next) + '_'
    const created = new Set()
    const aliases = new Map()
    // A few scenarios open multiple logical databases inside one synchronous
    // case. Namespace colliding schema objects only, preserving quoted values,
    // bound parameters and the actual DO cursor and transaction semantics.
    return { storage: { sql: { exec(statement, ...params) {
      if (/\bCREATE\b/i.test(statement)) {
        const ddl = /\bCREATE\s+(?:UNIQUE\s+)?(?:TABLE|INDEX|TRIGGER|VIEW)\s+(?:IF NOT EXISTS\s+)?(\w+)/gi
        for (const [, name] of statement.matchAll(ddl)) {
          if (created.has(name)) continue
          created.add(name)
          if (allocated.has(name)) aliases.set(name, prefix + name)
          allocated.add(name)
        }
      }
      if (aliases.size === 0) return sql.exec(statement, ...params)
      const query = statement.replace(/--[^\n]*|'(?:''|[^'])*'|\b\w+\b/g, token => aliases.get(token) ?? token)
      return sql.exec(query, ...params)
    } } } }
  }
}

export class Scenario {
  constructor(ctx) { this.ctx = ctx }
  async fetch(request) {
    const name = new URL(request.url).pathname.slice(1)
    if (name === 'inventory') {
      return Response.json(Object.getOwnPropertyNames(Cases)
        .filter(key => key.startsWith('case_')).map(key => key.slice(5)).sort())
    }
    const transact = callback => {
      const rollback = {}
      try {
        this.ctx.storage.transactionSync(() => {
          if (!callback()) throw rollback
        })
      } catch (err) {
        if (err !== rollback) throw err
      }
    }
    return new Response(Cases['case_' + name](databaseFactory(this.ctx), transact))
  }
}
export default {}
