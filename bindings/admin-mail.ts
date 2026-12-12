// Private service binding. The provider owns delivery and deduplication by attempt ID.
type Invitation = {
  idempotencyKey: string
  kind: 'creation-invitation' | 'ownership-transfer'
  email: string
  token: string
  locale: 'en' | 'fr'
  expiresAt: string
}
export interface Mail {
  invitationId: string
  attemptId: string
  inviteeName: ''
  actorKind: 'staff'
  invitationToken: string
  destination: string
  subject: string
  body: string
  schoolName: 'EDaya'
  inviteUrl: string
  expiresAt: string
  locale: 'en' | 'fr'
}
export function administrationMail(
  origin: string,
  send: (mail: Mail) => Promise<{ status: string }>,
) {
  return async (request: Request) => {
    if (request.method !== 'POST' || new URL(request.url).pathname !== '/send')
      return new Response(null, { status: 404 })
    const input = (await request.json()) as Invitation
    const transfer = input.kind === 'ownership-transfer'
    const link = new URL(
      transfer
        ? '/invite/school-ownership/link'
        : '/invite/school-creation/link',
      origin,
    )
    link.hash = new URLSearchParams({ token: input.token }).toString()
    const subject =
      input.locale === 'fr'
        ? transfer
          ? 'Accepter la propriété d’une école'
          : 'Créer votre école sur Edaya'
        : transfer
          ? 'Accept school ownership'
          : 'Create your school on Edaya'
    try {
      const result = await send({
        invitationId: input.idempotencyKey,
        attemptId: input.idempotencyKey,
        inviteeName: '',
        actorKind: 'staff',
        invitationToken: input.token,
        destination: input.email,
        subject,
        body: '<p>' + subject + '</p>',
        schoolName: 'EDaya',
        inviteUrl: link.toString(),
        expiresAt: input.expiresAt,
        locale: input.locale,
      })
      return Response.json(
        result.status === 'accepted'
          ? 'sent'
          : result.status === 'rejected'
            ? 'failed'
            : 'uncertain',
      )
    } catch {
      return Response.json('uncertain')
    }
  }
}
