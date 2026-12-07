import type { AnnouncementPriority, LocalizedNotificationContent, NotificationEnqueueInput, NotificationGatewayPort, NotificationKind, NotificationRecipient } from '@edaya/core'
import type { NotificationLocale } from '@edaya/notification-templates'
import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { AccessRepositories } from '../../shared/repositories'
import { MessageDelivery } from '@edaya/core'
import { renderSchoolEvent } from '@edaya/notification-templates'
import { AccessPolicies, createSystemActorMetadata } from '../access'
import { resolveRecipientSubjectId, uniqueNotificationRecipients } from './recipient-utils'

export function buildNotificationDeliveryId(schoolId: string, sourceKey: string, subjectId: string, recipient: Pick<NotificationRecipient, 'kind' | 'id'>): string {
  return `delivery:v2:${[schoolId, sourceKey, subjectId, recipient.kind, recipient.id].map(encodeURIComponent).join(':')}`
}

export interface DeliverNotificationDeps {
  notificationGateway: NotificationGatewayPort
  repositories: AccessRepositories<'accountNotificationLocales'> & Pick<SchoolRepositories, 'administration'>
}

export interface DeliverNotificationInput {
  schoolId: string
  kind: NotificationKind
  eventKey: string
  idempotencyKeyPrefix: string
  title: string
  body: string
  emailSubject?: string
  emailBody?: string
  smsBody?: string
  variables?: Readonly<Record<string, string>>
  enableEmail?: boolean
  enablePush?: boolean
  enableSms?: boolean
  recipients: readonly NotificationRecipient[]
  announcementId?: string
  priority?: AnnouncementPriority
  deliverAfter?: Date
  metadata?: Record<string, string>
  /** Platform school event rendered again in each recipient's language. */
  localized?: LocalizedNotificationContent
  /** Inbox and push copy per language, for alerts outside the school event catalog. */
  localize?: (locale: NotificationLocale) => { title: string, body: string }
}

type RecipientCopy = Pick<DeliverNotificationInput, 'title' | 'body' | 'emailSubject' | 'emailBody' | 'smsBody' | 'variables'>

/** Account choice from School's copy of Identity, else the sending school's default language. */
async function recipientLocales(repositories: Pick<SchoolRepositories, 'accountNotificationLocales' | 'schoolNotificationTemplates'>, schoolId: string, subjectIds: readonly string[]): Promise<(subjectId: string) => NotificationLocale> {
  const schoolDefault = (await repositories.schoolNotificationTemplates?.findById(schoolId))?.defaultLocale ?? 'fr'
  const choices = await repositories.accountNotificationLocales?.get(subjectIds) ?? new Map<string, NotificationLocale>()
  return subjectId => choices.get(subjectId) ?? schoolDefault
}

function copyFor(input: DeliverNotificationInput, locale: NotificationLocale | undefined): RecipientCopy {
  if (locale && input.localized) {
    const variables = input.localized.variables[locale]
    const rendered = renderSchoolEvent(input.localized.templateKey, locale, variables)
    return { title: rendered.title, body: rendered.body, emailSubject: rendered.emailSubject, emailBody: rendered.emailHtml, smsBody: rendered.smsBody, variables }
  }
  if (locale && input.localize)
    return { ...input.localize(locale), emailSubject: input.emailSubject, emailBody: input.emailBody, smsBody: input.smsBody, variables: input.variables }
  return { title: input.title, body: input.body, emailSubject: input.emailSubject, emailBody: input.emailBody, smsBody: input.smsBody, variables: input.variables }
}

export async function deliverNotification(
  deps: DeliverNotificationDeps,
  input: DeliverNotificationInput,
): Promise<void> {
  const repositories = deps.repositories
  const now = new Date()
  const resolved: Array<{ recipient: NotificationRecipient, subjectId: string }> = []
  for (const recipient of uniqueNotificationRecipients(input.recipients)) {
    const subjectId = await resolveRecipientSubjectId(repositories, recipient)
    if (subjectId && (!recipient.subjectId || recipient.subjectId === subjectId))
      resolved.push({ recipient, subjectId })
  }
  // Template flags constrain delivery. Purpose-specific channel requests (e.g. conversation push) are explicit.
  const explicit = !input.localized && [input.enableEmail, input.enablePush, input.enableSms].some(v => v !== undefined)
  const choice = explicit ? undefined : (await repositories.administration?.get('school', input.schoolId))?.data.notifications
  const route = explicit ? 'explicit' : choice ? choice.preferred ?? 'in_app' : 'legacy'
  const localeOf = input.localized || input.localize
    ? await recipientLocales(repositories, input.schoolId, resolved.map(entry => entry.subjectId))
    : undefined
  for (const { recipient, subjectId } of resolved) {
    const locale = localeOf?.(subjectId)
    const copy = copyFor(input, locale)

    const access = new AccessPolicies(createSystemActorMetadata({
      systemId: 'notify-adapter',
      schoolId: input.schoolId,
      requestId: input.idempotencyKeyPrefix,
      reason: input.eventKey,
    }), repositories)
    const repository = repositories.messageDeliveries.forAccess(await access.entity('messageDeliveries').readScope())
    const existing = (await repository.list({
      sourceKey: input.idempotencyKeyPrefix,
      subjectId,
      recipientKind: recipient.kind,
      recipientId: recipient.id,
      $limit: 1,
    }))[0]
    const deliveryId = existing?.id ?? buildNotificationDeliveryId(input.schoolId, input.idempotencyKeyPrefix, subjectId, recipient)
    const delivery = new MessageDelivery({
      id: deliveryId,
      schoolId: input.schoolId,
      announcementId: input.announcementId,
      eventKey: input.announcementId ? undefined : input.eventKey,
      sourceKey: input.idempotencyKeyPrefix,
      subjectId,
      recipientKind: recipient.kind,
      recipientId: recipient.id,
      title: copy.title,
      body: copy.body,
      createdAt: now,
      updatedAt: now,
    })
    const scope = await access.entity('messageDeliveries').assertSave(delivery, existing)
    if (!existing)
      await repositories.messageDeliveries.forAccess(scope).save(delivery)

    await deps.notificationGateway.enqueue({
      idempotencyKey: deliveryId,
      schoolId: input.schoolId,
      kind: input.kind,
      eventKey: input.eventKey,
      announcementId: input.announcementId,
      title: copy.title,
      body: copy.body,
      emailSubject: copy.emailSubject,
      emailBody: copy.emailBody,
      smsBody: copy.smsBody,
      variables: copy.variables,
      enableEmail: input.enableEmail,
      enablePush: input.enablePush,
      enableSms: input.enableSms ?? (route === 'sms' || route === 'whatsapp'),
      recipients: [{
        kind: recipient.kind,
        id: recipient.id,
        subjectId,
      }],
      priority: input.priority,
      deliverAfter: input.deliverAfter,
      metadata: {
        ...input.metadata,
        notificationRoute: route,
        deliveryId,
        recipientId: recipient.id,
        recipientKind: recipient.kind,
        ...(locale ? { locale } : {}),
      },
    })
  }
}

export async function deliverNotificationFromEnqueueInput(
  deps: DeliverNotificationDeps,
  input: NotificationEnqueueInput,
): Promise<void> {
  await deliverNotification(deps, {
    schoolId: input.schoolId,
    kind: input.kind,
    eventKey: input.eventKey,
    idempotencyKeyPrefix: input.idempotencyKey,
    title: input.title,
    body: input.body,
    emailSubject: input.emailSubject,
    emailBody: input.emailBody,
    smsBody: input.smsBody,
    variables: input.variables,
    enableEmail: input.enableEmail,
    enablePush: input.enablePush,
    enableSms: input.enableSms,
    recipients: input.recipients,
    announcementId: input.announcementId,
    priority: input.priority,
    deliverAfter: input.deliverAfter,
    metadata: input.metadata,
    localized: input.localized,
  })
}

export async function cancelNotificationDeliveries(
  deps: DeliverNotificationDeps,
  schoolId: string,
  sourceKey: string,
): Promise<void> {
  const repositories = deps.repositories
  const access = new AccessPolicies(createSystemActorMetadata({
    systemId: 'notify-adapter',
    schoolId,
    requestId: `cancel:${sourceKey}`,
    reason: 'Cancel notification source',
  }), repositories)
  const scope = await access.entity('messageDeliveries').readScope()
  const deliveries = await repositories.messageDeliveries.forAccess(scope).list({ sourceKey })
  for (const delivery of deliveries)
    await deps.notificationGateway.cancel(delivery.id, schoolId)
}
