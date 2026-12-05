export {
  isEphemeralDatabase,
  isPgliteDatabase,
  resolveMigrationDriver,
  resolvePersistedPgliteDataDir,
  resolvePgliteDataDir,
} from './lib/database-url'
export { createDefaultMappers, deserializeJsonb, rowToConstructorArgs } from './lib/mappers'
export type { MigrationDriver } from './lib/migrate'
export { getMigrationsFolder, runMigrations } from './lib/migrate'
export {
  LEGACY_MIGRATIONS_TABLE,
  MIGRATIONS_SCHEMA,
  SCHOOL_MIGRATIONS_TABLE,
} from './lib/migration-meta'
export {
  assertFinanceResetTarget,
  DISPOSABLE_FINANCE_TABLES,
  FINANCE_RESET_ALLOWED_TABLES,
  LEGACY_FINANCE_TABLES,
  resetDisposableFinanceRecords,
} from './lib/reset-finance'
export { observeSchoolWork, PostgresAtomicExecution, type PostgresTransactionalDb, transactionContext } from './lib/transaction'
export * as schema from './postgres-schema'
export { PostgresSchoolRepositories } from './postgres-school-repositories'
export { asStoreDatabase, PostgresStore, type StoreDatabase } from './postgres-store'
export { PostgresAdministrationStore } from './stores/administration-store'
export { PostgresCommandJournal } from './stores/command-journal-store'
export { PostgresDashboardProjections } from './stores/dashboard-projections-store'
export { DURABLE_WORK_MAX_ATTEMPTS, PostgresDurableWork } from './stores/durable-work-store'
export { PostgresImportStore } from './stores/import-store'

export { SchoolSchedulerSignals } from './stores/scheduler-signals'
