import { readdir, readFile } from 'node:fs/promises'
import { PGlite } from '@electric-sql/pglite'
import { expect, test } from 'bun:test'

test('legacy invitation preparation becomes provisional while previously used accounts keep their factors', async () => {
  const db = new PGlite()
  const directory = new URL('../drizzle/', import.meta.url)
  const migration = '0006_pending_invitation.sql'
  const apply = async (file: string) => db.exec(await readFile(new URL(file, directory), 'utf8'))
  try {
    for (const name of (await readdir(directory)).filter(name => name.endsWith('.sql') && name < migration).sort())
      await apply(name)
    for (const id of ['abandoned', 'used']) {
      await db.query('INSERT INTO identity.account(id,status,created_at) VALUES ($1,\'active\',1)', [id])
      await db.query('INSERT INTO identity.security_event(account_id,event,created_at) VALUES ($1,\'invitation_contact_verified\',1)', [id])
      await db.query('INSERT INTO identity.security VALUES ($1,$2)', [id, { secret: 'sealed', lastStep: 42 }])
    }
    await db.exec(`INSERT INTO identity.security_event(account_id,event,created_at) VALUES ('used','authentication_completed',2);
      INSERT INTO identity.invitation_redemption VALUES ('redemption',100,'{"accountId":"abandoned","enrollmentSecret":"sealed","prepared":true}');`)
    await apply(migration)
    expect((await db.query('SELECT id,status FROM identity.account ORDER BY id')).rows).toEqual([
      { id: 'abandoned', status: 'pending_invitation' },
      { id: 'used', status: 'active' },
    ])
    expect((await db.query('SELECT account_id FROM identity.security')).rows).toEqual([{ account_id: 'used' }])
    expect((await db.query('SELECT data->\'enrollmentStep\' AS step FROM identity.invitation_redemption')).rows).toEqual([{ step: 42 }])
  }
  finally { await db.close() }
})
