import type { NotificationEnqueueInput } from '@edaya/core'
import type { NotificationLocale } from '@edaya/notification-templates'
import type { NotificationTemplateKey } from './keys'
import type { NotificationTemplateService } from './notification-template-service'
import { readEventNotificationTemplate } from '@edaya/core'
import { invitationTemplate, isEventNotificationTemplateKey, NOTIFICATION_LOCALES, renderSchoolEvent, renderTemplateString } from '@edaya/notification-templates'

/** Variables for one language. A plain object is used as-is for every language. */
export type NotificationVariables = Readonly<Record<string, string>> | ((locale: NotificationLocale) => Readonly<Record<string, string>>)

export interface RenderNotificationEnqueueContentInput {
  schoolId: string
  templateKey: NotificationTemplateKey
  variables: NotificationVariables
}

export type RenderedNotificationEnqueueContent = Pick<
  NotificationEnqueueInput,
  'title' | 'body' | 'emailSubject' | 'emailBody' | 'smsBody' | 'enableEmail' | 'enablePush' | 'enableSms' | 'variables' | 'localized'
>

export function variablesFor(variables: NotificationVariables, locale: NotificationLocale): Readonly<Record<string, string>> {
  return typeof variables === 'function' ? variables(locale) : variables
}

/**
 * Prepares a school event for delivery. The top-level copy is rendered in the school's default
 * language; `localized` lets delivery render it again in each recipient's language.
 */
export async function renderNotificationEnqueueContent(
  templateService: NotificationTemplateService,
  input: RenderNotificationEnqueueContentInput,
): Promise<RenderedNotificationEnqueueContent> {
  if (!isEventNotificationTemplateKey(input.templateKey)) {
    throw new Error(`Cannot enqueue school notification for ${input.templateKey}`)
  }
  const settings = await templateService.resolveTemplateDocument(input.schoolId)
  const variables = Object.fromEntries(NOTIFICATION_LOCALES.map(locale => [locale, variablesFor(input.variables, locale)])) as Record<NotificationLocale, Readonly<Record<string, string>>>
  const locale = settings.defaultLocale
  const rendered = renderSchoolEvent(input.templateKey, locale, variables[locale])
  const entry = readEventNotificationTemplate(settings, input.templateKey)

  return {
    title: rendered.title,
    variables: variables[locale],
    body: rendered.body,
    emailSubject: rendered.emailSubject,
    emailBody: rendered.emailHtml,
    smsBody: rendered.smsBody,
    enableEmail: entry.enable_email,
    enablePush: entry.enable_push,
    enableSms: entry.enable_sms,
    localized: { templateKey: input.templateKey, variables },
  }
}

export interface RenderedInvitationContent {
  locale: NotificationLocale
  emailSubject: string
  emailBody: string
  smsBody: string
}

/** Renders invitation email and SMS copy in the school's default language. */
export async function renderInvitationContent(
  templateService: NotificationTemplateService,
  input: { schoolId: string, variables: Readonly<Record<string, string>> },
): Promise<RenderedInvitationContent> {
  const { defaultLocale } = await templateService.resolveTemplateDocument(input.schoolId)
  const template = invitationTemplate(defaultLocale)
  return {
    locale: defaultLocale,
    emailSubject: renderTemplateString(template.emailSubject, input.variables),
    emailBody: renderTemplateString(template.emailHtml, input.variables),
    smsBody: renderTemplateString(template.smsBody, input.variables),
  }
}
