import type { IdentityClient } from '../../identity/server/index'
import type { Environment } from '@/runtime/shared/env/schema'
import type { ApiRuntime } from '@/runtime/types'
import { createApiRuntime } from '@/runtime/shared/create-api-runtime'
import { runStartupMigrations } from '@/runtime/shared/run-startup-migrations'
import { buildSchoolApplication } from '@/runtime/shared/school-application'
import { createPgliteSchoolDatabase } from '@/runtime/shared/school-database'

export async function buildInMemoryApiRuntime(
  env: Environment,
  extras?: { identityClient?: IdentityClient },
): Promise<ApiRuntime> {
  if (env.RUNTIME !== 'in-memory') {
    throw new Error('buildInMemoryApiRuntime() requires RUNTIME=in-memory.')
  }

  const schoolHandle = await createPgliteSchoolDatabase(null)
  await runStartupMigrations(schoolHandle.db, env.DATABASE_URL)
  return createApiRuntime({
    env,
    identityClient: extras?.identityClient,
    resolveSchoolHandle: async () => schoolHandle,
    initSchoolApplication: (db, extras) => buildSchoolApplication(db, {
      databaseUrl: env.DATABASE_URL,
      env,
      identityDirectory: extras.identityClient.directory,
      notifyWriter: extras.notifyWriter,
      runMigrations: false,
    }),
  })
}
