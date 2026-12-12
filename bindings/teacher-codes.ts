import type { IdentityRuntime } from '../../edaya_backend/apps/api/src/identity/runtime'
type Target = { teacherId: string; schoolId: string; accountId: string }
type Issue = { requestId: string; identifierId: string; expiry: string }
type CodeRequest = {
  target: Target
  expiries: Record<string, number | null>
  issue: Issue | null
}

export async function teacherCode(identity: IdentityRuntime, request: Request) {
  const { target, expiries, issue } = (await request.json()) as CodeRequest
  const account = await identity.accountById(target.accountId)
  if (account?.status !== 'active')
    return Response.json(
      { message: 'An active account is required' },
      { status: 409 },
    )
  const transport = identity.quickCodeDelivery
  const contacts = account.identifiers
    .filter((i) => transport.supports(i.kind, i.value, false))
    .map((i) => ({
      id: i.id,
      channel: i.kind === 'email' ? ('email' as const) : ('sms' as const),
      hint:
        i.kind === 'email'
          ? i.value[0] + '***@' + i.value.split('@')[1]
          : '***' + i.value.slice(-4),
    }))
  if (!issue) {
    const current = await identity.quickCodes.active(target)
    return Response.json({
      contacts,
      expiries,
      active: current
        ? {
            channel: current.channel,
            hint: current.hint,
            expiry: current.expiry === null ? null : Number(current.expiry),
          }
        : null,
    })
  }
  const contact = contacts.find((c) => c.id === issue.identifierId)
  const expiry = expiries[issue.expiry]
  if (!contact || expiry === undefined)
    return Response.json(
      { message: 'Delivery or expiry unavailable' },
      { status: 409 },
    )
  const destination = account.identifiers.find(
    (i) => i.id === contact.id,
  )!.value
  const status = await identity.quickCodes.issue(
    target,
    { ...issue, ...contact, expiry },
    (code) =>
      transport.send(
        contact.channel,
        destination,
        code,
        expiry,
        issue.requestId,
        false,
      ),
  )
  return Response.json({ status })
}

type Stub = { fetch: (url: string, init: RequestInit) => Promise<Response> }
type Scope = { teacherId: string; schoolId: string }
export function teacherPolicy(
  platform: () => Stub,
  school: (id: string) => Stub,
) {
  const call = async (
    stub: Stub,
    path: string,
    body: unknown,
    subject = 'account-policy',
    extra = {},
  ) => {
    const response = await stub.fetch('https://edaya.internal/dispatch', {
      method: 'POST',
      body: JSON.stringify({
        path,
        body,
        method: 'GET',
        principal: { subject, assurance: 'verified' },
        ...extra,
      }),
    })
    return response.ok ? await response.json() : null
  }
  return {
    async teacherCodesAvailable() {
      return (await call(platform(), 'internal-teacher-codes', null)) === true
    },
    async teacherEligible(scope: Scope, subject: string) {
      const policy = await call(
        platform(),
        'internal-school-policy',
        scope.schoolId,
        subject,
      )
      if (!policy) return false
      return (
        (await call(
          school(scope.schoolId),
          'internal-teacher-eligible',
          scope,
          subject,
          { school: scope.schoolId, policy },
        )) === true
      )
    },
  }
}
