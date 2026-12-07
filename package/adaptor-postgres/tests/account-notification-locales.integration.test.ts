import { PGlite } from '@electric-sql/pglite'
import { expect, test } from 'bun:test'
import { drizzle } from 'drizzle-orm/pglite'
import { runMigrations } from '../src/lib/migrate'
import { PostgresAccountNotificationLocales } from '../src/stores/account-notification-locales'

test('account notification locale copy keeps the newest version and omits school-default accounts', async () => {
  const db = new PGlite()
  try {
    const connection = drizzle(db)
    await runMigrations(connection, { driver: 'pglite' })
    const store = new PostgresAccountNotificationLocales(connection)

    expect(await store.set('subject-a', 'en', 1)).toBe(true)
    expect(await store.set('subject-b', 'fr', 1)).toBe(true)
    expect(await store.set('subject-a', 'fr', 3)).toBe(true)
    // A late retry of an older change never overwrites the newer choice.
    expect(await store.set('subject-a', 'en', 2)).toBe(false)
    expect(await store.set('subject-b', null, 2)).toBe(true)

    expect(await store.get(['subject-a', 'subject-b', 'subject-missing'])).toEqual(new Map([['subject-a', 'fr']]))
    expect(await store.get([])).toEqual(new Map())
    expect((await db.query('SELECT subject_id, locale, version FROM notify.account_notification_locales ORDER BY subject_id')).rows).toEqual([
      { subject_id: 'subject-a', locale: 'fr', version: 3 },
      { subject_id: 'subject-b', locale: null, version: 2 },
    ])
  }
  finally { await db.close() }
}, 30000)
