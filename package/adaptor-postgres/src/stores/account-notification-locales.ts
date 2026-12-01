import type { AccountNotificationLocaleRepository } from '@edaya/core'
import type { SQL } from 'drizzle-orm'
import { sql } from 'drizzle-orm'
import { transactionContext } from '../lib/transaction'

interface Executor { execute: (query: SQL) => Promise<unknown> }

/** Read copy of Identity's account notification language, keyed by subject. */
export class PostgresAccountNotificationLocales implements AccountNotificationLocaleRepository {
  constructor(private readonly db: Executor) {}

  private async rows<T>(query: SQL): Promise<T[]> {
    const result = await ((transactionContext.getStore() as Executor | undefined) ?? this.db).execute(query)
    return (Array.isArray(result) ? result : (result as { rows: T[] }).rows) as T[]
  }

  async get(subjectIds: readonly string[]) {
    const ids = [...new Set(subjectIds)].filter(Boolean)
    if (ids.length === 0)
      return new Map<string, 'fr' | 'en'>()
    const rows = await this.rows<{ subject_id: string, locale: 'fr' | 'en' }>(sql`SELECT subject_id, locale FROM notify.account_notification_locales
      WHERE locale IS NOT NULL AND subject_id IN (${sql.join(ids.map(id => sql`${id}`), sql`, `)})`)
    return new Map(rows.map(row => [row.subject_id, row.locale]))
  }

  async set(subjectId: string, locale: 'fr' | 'en' | null, version: number) {
    const rows = await this.rows<{ subject_id: string }>(sql`INSERT INTO notify.account_notification_locales AS existing (subject_id, locale, version)
      VALUES (${subjectId}, ${locale}, ${version})
      ON CONFLICT (subject_id) DO UPDATE SET locale = excluded.locale, version = excluded.version, updated_at = clock_timestamp()
      WHERE existing.version < excluded.version
      RETURNING subject_id`)
    return rows.length > 0
  }
}
