import type { CreateIdentityRuntimeOptions, IdentityRuntime } from './runtime'
import type { IdentityClient } from './server'
import type { ApiSchoolApplication } from '@/lib/school-api/application'
import type { Environment as ApiEnvironment } from '@/runtime/shared/env/schema'
import { createAccountDirectory } from './directory'
import { parseEnv } from './env'
import { attachedIdentityRuntime, createIdentityRuntime } from './runtime'
import { verifyIdentityToken } from './server'
import { IdentityTokenError } from './server/claims'

/** One lazy Account connection owned by the enclosing API runtime. */
export function composeIdentity(env: ApiEnvironment, school: () => Promise<ApiSchoolApplication>, options: Pick<CreateIdentityRuntimeOptions, 'delivery' | 'smsRouter' | 'schoolReceipt' | 'whatsappTemplateStatus'> = {}) {
  let pending: Promise<IdentityRuntime> | undefined
  const resolve = () => pending ??= Promise.resolve(attachedIdentityRuntime(env) ?? createIdentityRuntime(parseEnv({
    ...env,
    BETTER_AUTH_URL: env.API_ORIGIN,
    FIRST_PARTY_API_ORIGINS: env.API_ORIGIN,
    RUNTIME: env.RUNTIME === 'in-memory' ? 'test' : env.RUNTIME,
    BETTER_AUTH_SECRET: env.BETTER_AUTH_SECRET ?? (env.NODE_ENV === 'production' ? undefined : 'local-account-secret-at-least-32-characters'),
  }, env.RUNTIME === 'worker' ? 'worker' : 'local'), {
    ...options,
    teacherCodesAvailable: async () => (await (await school()).administrationPolicy.settings()).teacherCodesEnabled,
    teacherEligible: async (scope, id) => {
      const app = await school()
      const policy = app.repositories.administration ? await app.administrationPolicy.school(scope.schoolId) : undefined
      const teacher = await app.repositories.teachers.findById(scope.teacherId)
      return (!policy || (policy.active && policy.teacherCodes)) && !!teacher?.isActive && teacher.schoolId === scope.schoolId && teacher.subjectId === id
    },
    privilegedPolicy: { async requiresTotp(accountId) {
      return env.REQUIRE_PRIVILEGED_TOTP === true && (await school()).accountRequiresPrivilegedTotp(accountId)
    } },
    // Identity and School use separate databases; School keeps a versioned read copy keyed by subject.
    notificationLanguageSync: async change => (await school()).setAccountNotificationLocale(change.accountId, change.locale, change.version),
  }))
  const client: IdentityClient = {
    directory: {
      ...createAccountDirectory(resolve),
      canSignInWithContact: async (kind, value) => (await resolve()).accounts.canSignInWithContact(kind, value),
    },
    async verifyAccessToken(token) {
      const identity = await resolve()
      const claims = await verifyIdentityToken(token, { issuer: env.API_ORIGIN, audience: env.API_ORIGIN, jwks: identity.keys.jwks })
      if (!claims.sid || !await identity.administration.sessionActive(claims.sub, claims.sid))
        throw new IdentityTokenError('expired', 'Session is no longer active')
      if (claims.teacherScope) {
        const app = await school()
        const policy = await app.administrationPolicy.school(claims.teacherScope.schoolId)
        if (!policy.active || !policy.teacherCodes)
          throw new IdentityTokenError('expired', 'Teacher code access is no longer available')
      }
      return claims
    },
  }
  return { resolve, client, async close() {
    if (pending)
      await (await pending).close()
  } }
}
