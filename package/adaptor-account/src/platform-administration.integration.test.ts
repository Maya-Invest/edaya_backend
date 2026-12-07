import type { AccountDatabase } from './repository'
import { PGlite } from '@electric-sql/pglite'
import { expect, test } from 'bun:test'
import { drizzle } from 'drizzle-orm/pglite'
import { runAccountMigrations } from './migrate'
import { accountAdministration } from './platform-administration'

test('revocation and its Account audit commit together, replay once and project idempotently after a School outage', async () => {
  const database = new PGlite()
  try {
    const db = drizzle(database)
    await runAccountMigrations(db, 'pglite')
    await database.query('INSERT INTO identity.account(id,status,created_at) VALUES (\'person\',\'active\',1)')
    await database.query('INSERT INTO identity.identifier(id,account_id,kind,value,verified_at,recovery_eligible) VALUES (\'email\',\'person\',\'email\',\'person@example.test\',1,true)')
    await database.query('INSERT INTO identity.session(digest,account_id,expires_at,data) VALUES (\'digest\',\'person\',$1,$2)', [Date.now() + 600000, JSON.stringify({ id: 'session', securityVersion: 0 })])
    const admin = accountAdministration(db as unknown as AccountDatabase)
    expect(await admin.sessionActive('person', 'session')).toBe(true)
    expect((await admin.find('Person@example.test'))?.activeSessions).toBe(1)
    const input = { subjectId: 'person', operatorId: 'operator', requestId: 'revoke', reason: 'User requested sign-out' }
    const first = await admin.revokeSessions(input)
    expect(await admin.revokeSessions(input)).toEqual(first)
    expect(await admin.sessionActive('person', 'session')).toBe(false)
    expect((await database.query('SELECT security_version FROM identity.account')).rows).toEqual([{ security_version: 1 }])
    await expect(admin.revokeSessions({ ...input, reason: 'Different request' })).rejects.toThrow('ACCOUNT_COMMAND_CONFLICT')
    await expect(admin.projectEvents(async () => {
      throw new Error('School offline')
    })).rejects.toThrow('School offline')
    expect((await database.query('SELECT id FROM identity.platform_operator_command WHERE projected_at IS NULL')).rows).toHaveLength(1)
    const projected = new Set<string>()
    await admin.projectEvents(async (event) => {
      projected.add(event.id)
    })
    await admin.projectEvents(async (event) => {
      projected.add(event.id)
    })
    expect(projected.size).toBe(1)
    expect((await database.query('SELECT id FROM identity.platform_operator_command WHERE projected_at IS NULL')).rows).toHaveLength(0)
  }
  finally { await database.close() }
}, 30000)
