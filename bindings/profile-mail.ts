// Private profile invitation delivery. Only the delivery provider receives the link.
export type ProfileInvitation = {
  invitationId: string
  actorKind: 'staff' | 'teacher' | 'guardian'
  inviteeName: string
  schoolName: string
  contactChannel: 'email' | 'phone'
  phoneMethod?: 'sms' | 'whatsapp'
  destination: string
  token: string
  expiresAt: string
  locale: 'fr' | 'en'
}
export function profileMail(
  origin: string,
  deliver: (
    value: ProfileInvitation & { inviteUrl: string },
  ) => Promise<'accepted' | 'rejected' | 'uncertain'>,
) {
  return async (request: Request) => {
    if (
      request.method !== 'POST' ||
      new URL(request.url).pathname !== '/invite'
    )
      return new Response(null, { status: 404 })
    const input = (await request.json()) as ProfileInvitation
    const inviteUrl = new URL(
      '/invite/' + input.actorKind + '/' + encodeURIComponent(input.token),
      origin,
    ).toString()
    try {
      const result = await deliver({ ...input, inviteUrl })
      return Response.json(
        result === 'accepted'
          ? 'submitted'
          : result === 'rejected'
            ? 'failed'
            : 'uncertain',
      )
    } catch {
      return Response.json('uncertain')
    }
  }
}
