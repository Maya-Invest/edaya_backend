// Private adapter. Preview operations render sample data and never call deliver.
import type { NotificationMessagingPort } from '../../edaya_backend/package/domain-core/src/ports/gateways/notification-messaging'
import { AccountInvitationKind } from '../../edaya_backend/package/domain-core/src/index'
import {
  renderTemplateString,
  invitationTemplate,
  renderSchoolEvent,
} from '../../edaya_backend/package/notification-templates/src/index'
import {
  sampleVariables,
  SAMPLE_INVITE_URL,
  type NotificationPreviewEvent,
} from '../../edaya_backend/package/domain-service/src/capabilities/notifications/templates/sample-variables'

type Preview = {
  input: {
    event: NotificationPreviewEvent
    channel: 'email' | 'push' | 'sms' | 'whatsapp'
    locale: 'fr' | 'en'
  }
  schoolName: string
  timeZone: string
}
async function preview(
  port: NotificationMessagingPort,
  { input, schoolName, timeZone }: Preview,
) {
  const { event, channel, locale } = input
  const variables = sampleVariables(event, locale, schoolName, timeZone)
  const destination =
    channel === 'email'
      ? 'preview@example.invalid'
      : channel === 'push'
        ? 'preview-device'
        : '+2250700000000'
  const base = { locale, attemptId: 'preview', destination }
  if (event === 'account_invitation') {
    if (channel === 'push')
      return { available: false, reason: 'CHANNEL_NOT_USED_FOR_INVITATIONS' }
    const template = invitationTemplate(locale)
    return port.preview({
      purpose: 'invitation',
      channel,
      message: {
        ...base,
        invitationId: 'preview',
        schoolName,
        inviteeName: variables.inviteeName ?? '',
        actorKind: AccountInvitationKind.Guardian,
        invitationToken: 'sample',
        inviteUrl: SAMPLE_INVITE_URL,
        expiresAt: variables.expiresAt ?? '',
        subject: renderTemplateString(template.emailSubject, variables),
        body: renderTemplateString(
          channel === 'email' ? template.emailHtml : template.smsBody,
          variables,
        ),
      },
    })
  }
  const content = renderSchoolEvent(event, locale, variables)
  return port.preview({
    purpose: 'business',
    channel,
    message: {
      ...base,
      deliveryId: 'preview',
      eventKey: event,
      variables,
      subject: channel === 'email' ? content.emailSubject : content.title,
      body:
        channel === 'email'
          ? content.emailHtml
          : channel === 'push'
            ? content.body
            : content.smsBody,
      ...(channel === 'email' ? { plainText: content.body } : {}),
    },
  })
}

export function notificationBinding(
  port: NotificationMessagingPort,
  deliver: (request: Request) => Promise<Response>,
) {
  return async function (request: Request) {
    if (request.method !== 'POST') return new Response(null, { status: 405 })
    switch (new URL(request.url).pathname) {
      case '/availability':
        return Response.json(await port.availability())
      case '/preview':
        return Response.json(
          await preview(port, (await request.json()) as Preview),
        )
      case '/deliver':
        return deliver(request)
      default:
        return new Response(null, { status: 404 })
    }
  }
}
