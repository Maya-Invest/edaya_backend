import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { PGlite } from '@electric-sql/pglite'
import { expect, test } from 'bun:test'
import { getMigrationsFolder } from '../src/lib/migrate'

test('0007 cutover drops retired auth tables while keeping Better Auth core tables intact', async () => {
  const db = new PGlite()
  const migrationsDir = getMigrationsFolder()
  const cutover = '0007_drop_legacy_auth_tables.sql'
  const migrate = (name: string) => db.exec(readFileSync(join(migrationsDir, name), 'utf8'))

  try {
    for (const file of readdirSync(migrationsDir).filter(name => /^\d{4}_.+\.sql$/.test(name) && name < cutover).sort()) {
      await migrate(file)
    }

    await db.exec(`
      INSERT INTO auth."user" (id, name, email, email_verified, created_at, updated_at)
      VALUES ('usr-1', 'Alice', 'alice@example.test', true, now(), now());

      INSERT INTO auth.session (id, expires_at, token, created_at, updated_at, user_id)
      VALUES ('ses-1', now() + interval '1 day', 'tok-1', now(), now(), 'usr-1');

      INSERT INTO auth.account (id, account_id, provider_id, user_id, created_at, updated_at)
      VALUES ('acc-1', 'alice@example.test', 'email-otp', 'usr-1', now(), now());

      INSERT INTO auth.verification (id, identifier, value, expires_at, created_at, updated_at)
      VALUES ('ver-1', 'alice@example.test', 'hashed-code', now() + interval '5 minutes', now(), now());

      INSERT INTO auth.edaya_access_tokens (digest, session_id, created_at, expires_at)
      VALUES ('digest-1', 'ses-1', now(), now() + interval '1 hour');

      INSERT INTO auth.edaya_auth_rate_buckets (id, attempts, expires_at)
      VALUES ('bucket-1', 1, now() + interval '5 minutes');

      INSERT INTO auth.jwks (id, public_key, private_key, created_at)
      VALUES ('jwk-1', 'pub', 'priv', now());
    `)

    await migrate(cutover)
    await migrate(cutover)

    const authTables = await db.query<{ tablename: string }>(`
      SELECT tablename
      FROM pg_tables
      WHERE schemaname = 'auth'
      ORDER BY tablename
    `)
    expect(authTables.rows.map(row => row.tablename)).toEqual([
      'account',
      'session',
      'user',
      'verification',
    ])

    expect((await db.query<{ id: string }>('SELECT id FROM auth."user"')).rows).toEqual([{ id: 'usr-1' }])
    expect((await db.query<{ id: string }>('SELECT id FROM auth.session')).rows).toEqual([{ id: 'ses-1' }])
    expect((await db.query<{ id: string }>('SELECT id FROM auth.account')).rows).toEqual([{ id: 'acc-1' }])
    expect((await db.query<{ id: string }>('SELECT id FROM auth.verification')).rows).toEqual([{ id: 'ver-1' }])
  }
  finally {
    await db.close()
  }
}, 30_000)
