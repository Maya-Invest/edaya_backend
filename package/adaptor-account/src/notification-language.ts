import type { NotificationLanguage, NotificationLanguageChange, NotificationLanguageRepositoryPort } from '@edaya/account'
import type { AccountDatabase } from './repository'
import { sql } from 'drizzle-orm'
import { rows } from './repository'

interface ChangeRow { accountId: string, locale: NotificationLanguage, version: string | number }

function change(row: ChangeRow): NotificationLanguageChange {
  return { accountId: row.accountId, locale: row.locale, version: Number(row.version) }
}

/** Account notification language with a per-account version used to sync School's read copy. */
export function notificationLanguages(db: AccountDatabase): NotificationLanguageRepositoryPort {
  return {
    async get(accountId) {
      const [row] = rows<{ locale: NotificationLanguage }>(await db.execute(sql`SELECT locale FROM identity.notification_language WHERE account_id=${accountId}`))
      return row?.locale ?? null
    },
    async save(accountId, locale, now) {
      const [row] = rows<ChangeRow>(await db.execute(sql`INSERT INTO identity.notification_language AS existing (account_id,locale,version,updated_at)
        VALUES (${accountId},${locale},1,${now})
        ON CONFLICT (account_id) DO UPDATE SET locale=excluded.locale, version=existing.version+1, updated_at=excluded.updated_at
        RETURNING account_id AS "accountId", locale, version`))
      return change(row!)
    },
    async markSynced(accountId, version) {
      await db.execute(sql`UPDATE identity.notification_language SET synced_version=${version} WHERE account_id=${accountId} AND synced_version<${version}`)
    },
    async unsynced(limit) {
      return rows<ChangeRow>(await db.execute(sql`SELECT account_id AS "accountId", locale, version FROM identity.notification_language
        WHERE synced_version<version ORDER BY updated_at LIMIT ${limit}`)).map(change)
    },
  }
}
