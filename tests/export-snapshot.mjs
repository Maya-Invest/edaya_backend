// Optional comparison with the pinned database migrations. Only synthetic rows.
import { PGlite } from '../../edaya_backend/node_modules/@electric-sql/pglite/dist/index.js'
import assert from 'node:assert/strict'
import { readdirSync, readFileSync, writeFileSync, mkdtempSync } from 'node:fs'
import { resolve } from 'node:path'
import { randomBytes, createHash, createDecipheriv } from 'node:crypto'
import { spawnSync } from 'node:child_process'

const db = new PGlite()
const migrations = resolve('../edaya_backend/package/adaptor-account/drizzle')
try {
  for (const file of readdirSync(migrations)
    .filter((f) => f.endsWith('.sql'))
    .sort()) {
    await db.exec(readFileSync(resolve(migrations, file), 'utf8'))
  }
  await db.exec(
    "INSERT INTO identity.account SELECT 'user'||n,'active','Generated',2,1700000000000 FROM generate_series(1,205) n",
  )
  await db.exec(
    "INSERT INTO identity.identifier(id,account_id,kind,value,verified_at,recovery_eligible,messaging_primary) SELECT 'i'||id,id,'email',id||'@example.test',created_at,true,true FROM identity.account",
  )
  await db.exec(
    "INSERT INTO identity.session VALUES('forbidden-marker','user1',2000000000000,'{}')",
  )
  await db.exec(
    "INSERT INTO identity.identifier(id,account_id,kind,value,verified_at,recovery_eligible,revoked_at) VALUES('extra','user1','email','forbidden-marker@example.test',1000,true,1111)",
  )
  await db.exec(
    "INSERT INTO identity.provider_link VALUES('test','synthetic','user1','email','user1@example.test')",
  )
  await db.exec(
    "INSERT INTO identity.notification_language VALUES('user1','fr',3,0,123456)",
  )
  await db.exec(
    "INSERT INTO identity.terms_acceptance VALUES('user1','t1','fr','hash',1000)",
  )
  const results = await db.exec(
    readFileSync('scripts/export-accounts.sql', 'utf8'),
  )
  const lines = results.flatMap((result) =>
    result.rows.map((row) => Object.values(row)[0]),
  )
  assert.equal(lines.at(-1), 'END:205')
  const input =
    lines
      .map((row) => (typeof row === 'string' ? row : JSON.stringify(row)))
      .join('\n') + '\n'
  assert.ok(!input.includes('forbidden-marker'))
  const dir = mkdtempSync('.local/synthetic-export-')
  const key = randomBytes(32)
  const file = resolve(dir, 'key.json')
  writeFileSync(
    file,
    JSON.stringify({
      ACCOUNT_SECURITY_KEYS: JSON.stringify({ v1: key.toString('base64') }),
    }),
    { mode: 0o600 },
  )
  const target = resolve(dir, 'copy')
  const binary = resolve(
    process.env.CARGO_TARGET_DIR || 'target',
    'debug/examples/staging_accounts',
  )
  const run = (data) =>
    spawnSync(binary, ['--seal', target], {
      input: data,
      encoding: 'utf8',
      env: { EDAYA_STAGING_SECRETS: file },
    })
  assert.notEqual(run(input.split('END:')[0]).status, 0)
  const result = run(input)
  assert.equal(result.status, 0, result.stderr)
  assert.equal(readdirSync(target).length, 3)
  let digest = result.stdout.trim().split(' ').at(-1)
  const rows = []
  while (digest) {
    const raw = readFileSync(resolve(target, digest + '.sealed'), 'utf8')
    assert.equal(createHash('sha256').update(raw).digest('hex'), digest)
    const [, nonce, encoded] = raw.split('.')
    const bytes = Buffer.from(encoded, 'base64url')
    const cipher = createDecipheriv(
      'aes-256-gcm',
      key,
      Buffer.from(nonce, 'base64url'),
    )
    cipher.setAuthTag(bytes.subarray(-16))
    cipher.setAAD(Buffer.from('edaya:migration/edaya-staging-rs/1:v1'))
    const batch = JSON.parse(
      Buffer.concat([
        cipher.update(bytes.subarray(0, -16)),
        cipher.final(),
      ]).toString(),
    )
    assert.equal(batch.target, 'edaya-staging-rs')
    rows.push(...batch.rows)
    digest = batch.next
  }
  assert.equal(rows.length, 205)
  assert.equal(rows[0].providers[0].subject, 'synthetic')
  assert.equal(rows[0].language.locale, 'fr')
  assert.equal(rows[0].terms[0].version, 't1')
  console.log(
    'PASS read-only identity export and sealed copy of 205 synthetic accounts, no sessions or revoked identifiers',
  )
} finally {
  await db.close()
}
