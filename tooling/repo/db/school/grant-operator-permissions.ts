import type { Invocation } from '../../ops/command-tree'
import { PostgresAtomicExecution, PostgresCommandJournal, PostgresSchoolRepositories, resolveMigrationDriver, resolvePgliteDataDir } from '@edaya/adaptor-postgres'
import { CommandExecution, grantReviewedOperatorPermissions } from '@edaya/service'
import { PGlite } from '@electric-sql/pglite'
import { drizzle as drizzlePglite } from 'drizzle-orm/pglite'
import { drizzle as drizzlePostgres } from 'drizzle-orm/postgres-js'
import postgres from 'postgres'
import { resolveMigrationTarget } from './lib/resolve-migration-target'

export async function runReviewedGrant(invocation: Invocation) {
  const target = invocation.positionals[0]
  if (target !== 'local' && target !== 'staging' && target !== 'production')
    throw new Error('Invalid target')
  function required(key: string) {
    const value = invocation.options[key]
    if (typeof value !== 'string' || !value.trim())
      throw new Error(`${key} is required`)
    return value
  }
  // Parse explicit selectors before opening a connection. Never infer targets from bootstrap emails.
  const input = { requestId: required('--request-id'), operatorIds: required('--operator-ids').split(',').map(value => value.trim()), permissions: required('--permissions').split(',').map(value => value.trim()), reason: required('--reason') }
  const { databaseUrl } = resolveMigrationTarget(target)
  const handle = resolveMigrationDriver(databaseUrl) === 'pglite'
    ? (() => {
        const client = new PGlite(resolvePgliteDataDir(databaseUrl))
        return { db: drizzlePglite(client), dispose: () => client.close() }
      })()
    : (() => {
        const client = postgres(databaseUrl, { max: 1 })
        return { db: drizzlePostgres(client), dispose: () => client.end({ timeout: 5 }) }
      })()
  try {
    const repositories = new PostgresSchoolRepositories(handle.db)
    const atomic = new PostgresAtomicExecution(handle.db)
    const result = await grantReviewedOperatorPermissions(repositories.platformUsers, new CommandExecution(atomic, new PostgresCommandJournal()), input)
    console.log(`Granted reviewed permissions to ${result.changed.length} active operators.`)
  }
  finally { await handle.dispose() }
}
