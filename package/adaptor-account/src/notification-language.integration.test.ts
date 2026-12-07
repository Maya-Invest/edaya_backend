import type { AccountDatabase } from './repository'
import { PGlite } from '@electric-sql/pglite'
import { expect, test } from 'bun:test'
import { drizzle } from 'drizzle-orm/pglite'
import { runAccountMigrations } from './migrate'
import { notificationLanguages } from './notification-language'

test('notification language versions each change and tracks what School acknowledged', async () => {
  const pglite = new PGlite()
  try {
    const db = drizzle(pglite)
    await runAccountMigrations(db, 'pglite')
    await pglite.query('INSERT INTO identity.account(id,status,created_at) VALUES ($1,\'active\',1)', ['account-1'])
    const store = notificationLanguages(db as unknown as AccountDatabase)

    expect(await store.get('account-1')).toBeNull()
    expect(await store.save('account-1', 'en', 10)).toEqual({ accountId: 'account-1', locale: 'en', version: 1 })
    expect(await store.save('account-1', null, 20)).toEqual({ accountId: 'account-1', locale: null, version: 2 })
    expect(await store.get('account-1')).toBeNull()
    expect(await store.unsynced(10)).toEqual([{ accountId: 'account-1', locale: null, version: 2 }])

    await store.markSynced('account-1', 2)
    // A stale acknowledgement cannot move the synced version backwards.
    await store.markSynced('account-1', 1)
    expect(await store.unsynced(10)).toEqual([])

    expect(await store.save('account-1', 'fr', 30)).toEqual({ accountId: 'account-1', locale: 'fr', version: 3 })
    expect(await store.unsynced(10)).toEqual([{ accountId: 'account-1', locale: 'fr', version: 3 }])
  }
  finally { await pglite.close() }
}, 30000)
