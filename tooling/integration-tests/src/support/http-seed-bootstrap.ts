import type { HttpSeedClient } from '@edaya/seeding/http'
import process from 'node:process'
import { admittedCreationInvitation } from '@api-tests/support/reviewed-onboarding-request'
import { resolveDevSeedContext } from '@edaya/fixtures/meta/resolve-dev-seed-context'
import { resolveSeedingApiKeyForSchool } from '@edaya/fixtures/meta/school-profiles'
import { SEED_SCHOOL_ID } from '@edaya/fixtures/shared/ids'
import { bootstrapHttpCoreSession, HttpAuthProvisioner } from '@edaya/seeding/bootstrap'
import { runHttpDevSeeds } from '@edaya/seeding/http'

const DOMAIN_SCOPES = ['school', 'auth:link', 'access'] as const

export interface BootstrapHttpSeedOptions {
  withProfilePhotos?: boolean
}

/** Minimal HTTP seed chain for doctor/validate slice tests (no full `scope: all` orchestration). */
export async function bootstrapHttpSeedForDiagnostics(
  client: HttpSeedClient,
  application: Parameters<typeof admittedCreationInvitation>[0],
  options: BootstrapHttpSeedOptions = {},
): Promise<string> {
  const started = performance.now()
  await runHttpDevSeeds({ client, scope: 'auth' })
  const seed = resolveDevSeedContext()
  const owner = seed.staffAccounts.find(row => row.staffId === seed.minimalStaffId)!
  const { subjectId } = await new HttpAuthProvisioner(client).ensureUser({ email: owner.email, name: 'Seed owner', password: seed.authPassword })
  const invitation = await admittedCreationInvitation(application, owner.email, subjectId)
  await bootstrapHttpCoreSession(client, invitation)

  await runHttpDevSeeds({
    client,
    scope: 'service-account',
    provisionServiceAccount: true,
  })

  const serviceAccountApiKey = resolveSeedingApiKeyForSchool(SEED_SCHOOL_ID)

  for (const scope of DOMAIN_SCOPES) {
    await runHttpDevSeeds({
      client,
      scope,
      serviceAccountApiKey,
      provisionServiceAccount: false,
    })
  }

  if (options.withProfilePhotos) {
    await runHttpDevSeeds({
      client,
      scope: 'profile-pictures',
      serviceAccountApiKey,
      provisionServiceAccount: false,
    })
  }

  process.stdout.write(`[fixture bootstrap] ${JSON.stringify({ kind: 'http-seed', durationMs: performance.now() - started })}\n`)
  return serviceAccountApiKey
}
