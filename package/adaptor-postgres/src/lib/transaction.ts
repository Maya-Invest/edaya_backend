import type { AtomicExecutionPort } from '@edaya/core'
import type { SQL } from 'drizzle-orm'
import { AsyncLocalStorage } from 'node:async_hooks'
import { sql } from 'drizzle-orm'

export const transactionContext = new AsyncLocalStorage<unknown>()

// Local requests can share a database handle. The observer belongs to one async request.
const schoolWorkObserver = new AsyncLocalStorage<{ committed: boolean, onCommit: () => void }>()

export function observeSchoolWork<T>(onCommit: () => void, operation: () => T): T {
  return schoolWorkObserver.run({ committed: false, onCommit }, operation)
}

export interface PostgresTransactionalDb {
  transaction: (fn: (tx: unknown) => Promise<unknown>, config?: { isolationLevel: 'repeatable read', accessMode: 'read only' }) => Promise<unknown>
}

export class PostgresAtomicExecution implements AtomicExecutionPort {
  constructor(private readonly db: PostgresTransactionalDb) {}

  async execute<T>(operation: () => Promise<T>, options?: { lockKeys?: readonly string[], readSnapshot?: boolean }): Promise<T> {
    const run = async (tx: unknown) => {
      // Stable ordering and transaction-scoped locks work across API instances.
      // Hash collisions only serialize unrelated operations; they cannot bypass a lock.
      for (const key of [...new Set(options?.lockKeys ?? [])].sort()) {
        await (tx as { execute: (query: SQL) => Promise<unknown> })
          .execute(sql`SELECT pg_advisory_xact_lock(hashtextextended(${key}, 0))`)
      }
      return operation()
    }
    const activeTransaction = transactionContext.getStore()
    if (activeTransaction) {
      return await run(activeTransaction)
    }

    const observer = schoolWorkObserver.getStore()
    let changed = false
    const result = await this.db.transaction(async (tx) => {
      const value = await transactionContext.run(tx, () => run(tx))
      if (observer && !observer.committed && !options?.readSnapshot) {
        type Rows = { changed: boolean | null }[]
        const result = await (tx as { execute: (query: SQL) => Promise<{ rows: Rows } | Rows> })
          .execute(sql`SELECT current_setting('edaya.scheduler_changed', true) = 'yes' AS changed`)
        const rows = Array.isArray(result) ? result : result.rows
        changed = rows[0]?.changed === true
      }
      return value
    }, options?.readSnapshot ? { isolationLevel: 'repeatable read', accessMode: 'read only' } : undefined)
    if (changed && observer && !observer.committed) {
      observer.committed = true
      observer.onCommit()
    }
    return result as T
  }
}
