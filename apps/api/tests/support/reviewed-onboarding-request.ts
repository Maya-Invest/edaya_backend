import type { ApiSchoolApplication } from '@/lib/school-api/application'
import { Buffer } from 'node:buffer'

interface RequestApp { request: (request: Request) => Response | Promise<Response> }

/** Arrange the state produced by a successful claim. HTTP fixture suites cover the claim itself. */
export async function admittedCreationInvitation(application: ApiSchoolApplication, email: string, subjectId: string, id: string = crypto.randomUUID()) {
  const store = application.repositories.administration!
  await application.atomicExecution.execute(async () => {
    if (await store.get('creation-invitation', id))
      return
    await store.put('creation-invitation', id, {
      email,
      locale: 'en',
      status: 'pending',
      tokenHash: crypto.randomUUID(),
      encryptedToken: null,
      expiresAt: new Date(Date.now() + 86400000).toISOString(),
      createdBy: 'fixture-platform',
      admittedSubjectId: subjectId,
      consumedBy: null,
      schoolId: null,
      delivery: 'sent',
      deliveryVersion: 1,
      deliveryFailure: null,
      outgoingOwner: null,
      retainOutgoingStaff: false,
    }, 0)
  })
  return id
}

export async function requestReviewedOnboarding(app: RequestApp, application: ApiSchoolApplication, request: Request): Promise<Response> {
  const payload = request.headers.get('authorization')!.split('.')[1]!
  const { sub, email } = JSON.parse(Buffer.from(payload, 'base64url').toString())
  const body = await request.json() as Record<string, unknown>
  const creationInvitationId = await admittedCreationInvitation(application, email, sub, typeof body.requestId === 'string' ? body.requestId : undefined)
  return app.request(new Request(request.url, { method: request.method, headers: request.headers, body: JSON.stringify({ ...body, creationInvitationId }) }))
}
