export type { MigrationDriver } from './lib/migrate'
export { getMigrationsFolder, runMigrations } from './lib/migrate'
export { AUTH_MIGRATIONS_TABLE, MIGRATIONS_SCHEMA } from './lib/migration-meta'
export * as authSchema from './schema'

export { assertStagingFixtureTarget } from './staging-target'
