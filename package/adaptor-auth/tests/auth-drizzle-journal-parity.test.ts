import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, test } from 'bun:test'
import { getMigrationsFolder } from '../src/lib/migrate'
import { assertStagingFixtureTarget } from '../src/staging-target'

describe('auth drizzle migration journal parity', () => {
  test('every auth migration sql file is registered in meta/_journal.json in order', () => {
    const migrationsDir = getMigrationsFolder()
    const journal = JSON.parse(
      readFileSync(join(migrationsDir, 'meta/_journal.json'), 'utf8'),
    ) as { entries: Array<{ idx: number, tag: string }> }

    const sqlTags = readdirSync(migrationsDir)
      .filter(name => /^\d{4}_.+\.sql$/.test(name))
      .map(name => name.replace(/\.sql$/, ''))
      .sort()

    expect(journal.entries.map(entry => entry.tag)).toEqual(sqlTags)
    expect(journal.entries.map(entry => entry.idx)).toEqual(journal.entries.map((_, index) => index))
  })
})

describe('assertStagingFixtureTarget', () => {
  test('accepts the exact staging host, database, and role', () => {
    expect(() =>
      assertStagingFixtureTarget(
        'postgres://identity_role:secret@ep-staging.neon.tech/identity_db',
        'ep-staging.neon.tech',
        'identity_db',
        'identity_role',
      ),
    ).not.toThrow()
  })

  test('rejects pooler hosts and mismatched target components', () => {
    expect(() =>
      assertStagingFixtureTarget(
        'postgres://identity_role:secret@ep-staging-pooler.neon.tech/identity_db',
        'ep-staging-pooler.neon.tech',
        'identity_db',
        'identity_role',
      ),
    ).toThrow()
  })
})
