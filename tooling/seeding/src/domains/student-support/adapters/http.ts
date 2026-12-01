import type { HttpSeedClient } from '../../../transport/http/client'
import type { CoreHttpRequestOptions } from '../../../transport/http/core-entity'
import type { StudentSupportSeedPort } from '../port'
import { resolveDevSeedContext } from '@edaya/fixtures/meta/resolve-dev-seed-context'
import { signInViaHttp } from '../../../bootstrap/auth/http-provisioner'
import { withSeedPortError } from '../../../support/seed-port-error'
import { postCoreCommand } from '../../../transport/http/core-entity'

export interface CreateHttpStudentSupportSeedPortOptions {
  client: HttpSeedClient
  serviceAccountApiKey?: string
}

export function createHttpStudentSupportSeedPort(
  options: CreateHttpStudentSupportSeedPortOptions,
): StudentSupportSeedPort {
  const requestOptions: CoreHttpRequestOptions = {
    client: options.client,
    serviceAccountApiKey: options.serviceAccountApiKey,
    requestId: 'http-student-support-seed',
  }
  const humanRequestOptions: CoreHttpRequestOptions = {
    client: options.client,
    requestId: 'http-student-support-seed',
  }

  return {
    upsertStudentHealthProfile: record =>
      withSeedPortError('studentSupport.upsertStudentHealthProfile', async () => {
        // Emergency health writes are human-only and require a verified owner session rather than the seeding service account.
        if (!options.client.cookieHeader()) {
          const context = resolveDevSeedContext()
          await signInViaHttp(options.client, {
            email: context.minimalStaffEmail,
            password: context.authPassword,
          })
        }
        await postCoreCommand(humanRequestOptions, 'upsertStudentHealthProfile', record)
      }),
    createStudentNote: record => withSeedPortError('studentSupport.createStudentNote', async () => {
      await postCoreCommand(requestOptions, 'createStudentNote', record)
    }),
  }
}
