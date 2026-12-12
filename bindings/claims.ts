// Private adapter for the existing issuer's cookie, enrollment and OTP flow.
// The issuer calls these three operations only through the Platform namespace.
import { createRouter } from '../../edaya_backend/apps/api/src/http/create-app'
import identityClaims from '../../edaya_backend/apps/api/src/identity/invitation-claims.routes'
import type { IdentityRuntime } from '../../edaya_backend/apps/api/src/identity/runtime'
import type { ApiSchoolApplication } from '../../edaya_backend/apps/api/src/lib/school-api/application'
import type { ApiRuntime } from '../../edaya_backend/apps/api/src/runtime/types'
import { BusinessRuleViolationError } from '../../edaya_backend/package/domain-core/src/domain/shared/business-rule-error'

type Review = NonNullable<
  Awaited<ReturnType<ApiSchoolApplication['reviewInvitationClaim']>>
> & {
  schoolId?: string
  privileged: boolean
  version: number
}
type Stub = { fetch: (url: string, init: RequestInit) => Promise<Response> }
export function claimIdentity(
  identity: IdentityRuntime,
  secret: string,
  platform: () => Stub,
) {
  if (!secret) throw Error('Invitation key required')
  async function send<T>(
    action: 'review' | 'contact' | 'accept',
    body: unknown,
  ) {
    const response = await platform().fetch('https://edaya.internal/dispatch', {
      method: 'POST',
      body: JSON.stringify({
        method: 'POST',
        path: 'internal-claim-' + action,
        principal: { subject: 'invitation-issuer', assurance: 'verified' },
        body,
      }),
    })
    if (response.status === 409) {
      const { code, message } = (await response.json()) as {
        code: string
        message: string
      }
      throw new BusinessRuleViolationError(code, message)
    }
    if (!response.ok) throw Error('Invitation store unavailable')
    return (await response.json()) as T
  }
  const school: Pick<
    ApiSchoolApplication,
    'reviewInvitationClaim' | 'redeemInvitationClaim'
  > = {
    async reviewInvitationClaim(digest) {
      return (await send<Review | null>('review', digest)) ?? undefined
    },
    async redeemInvitationClaim(id, requestId, prepare) {
      const current = await send<Review | null>('contact', id)
      if (!current) return undefined
      const subjectId = await prepare(
        {
          contactValue: current.value,
          contactChannel: current.channel,
          acceptedSubjectId: current.acceptedSubjectId ?? undefined,
        },
        current.privileged,
      )
      if (subjectId)
        await send('accept', {
          id,
          requestId,
          subjectId,
          version: current.version,
        })
      return {
        subjectId,
        kind: current.kind,
        schoolId: current.schoolId ?? undefined,
        creationInvitationId:
          current.kind === 'school-creation' ? id : undefined,
      }
    },
  }
  const app = createRouter()
  app.use('*', async (c, next) => {
    c.set('apiRuntime', {
      getIdentityRuntime: async () => identity,
    } as ApiRuntime)
    c.set('schoolApp', school as ApiSchoolApplication)
    await next()
  })
  app.route('/', identityClaims)
  return async (req: Request) =>
    app.request(
      req.url,
      {
        method: req.method,
        headers: Object.fromEntries(req.headers.entries()),
        body: await req.arrayBuffer(),
      },
      {
        BETTER_AUTH_SECRET: secret,
        NODE_ENV: identity.env.NODE_ENV,
        RUNTIME: identity.env.RUNTIME,
      },
    )
}
