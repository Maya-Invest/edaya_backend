import type { EventNotificationTemplateKey } from './keys'
import type { Localized, NotificationLocale } from './locale'
import { EVENT_NOTIFICATION_TEMPLATE_KEYS } from './keys'
import { renderTemplateString } from './render'

/** Wording for one school event on every channel it can use. */
export interface SchoolEventTemplate {
  /** Inbox and push. */
  title: string
  body: string
  emailSubject: string
  emailHtml: string
  smsBody: string
}

interface PlainEventText {
  title: string
  body: string
  /** Overrides the default `<p>body</p>` email body. */
  emailHtml?: string
  /** Overrides the default `title: body` SMS body. */
  smsBody?: string
}

const SCHOOL_EVENT_TEXT: Record<EventNotificationTemplateKey, Localized<PlainEventText>> = {
  'announcement.published': {
    fr: {
      title: '{{schoolName}}: {{announcementTitle}}',
      body: '{{announcementBodyShort}}',
      emailHtml: '<p>{{announcementBody}}</p>',
      smsBody: '{{schoolName}}: {{announcementTitle}} — {{announcementBodyShort}}',
    },
    en: {
      title: '{{schoolName}}: {{announcementTitle}}',
      body: '{{announcementBodyShort}}',
      emailHtml: '<p>{{announcementBody}}</p>',
      smsBody: '{{schoolName}}: {{announcementTitle}} — {{announcementBodyShort}}',
    },
  },
  'report_card.published': {
    fr: { title: 'Bulletin — {{studentName}}', body: 'Les résultats de {{periodName}} pour {{classGroupName}} sont disponibles.' },
    en: { title: 'Report card — {{studentName}}', body: '{{periodName}} results for {{classGroupName}} are available.' },
  },
  'attendance.recorded': {
    fr: { title: '{{studentName}} — {{statusLabel}}', body: '{{sessionTitle}} le {{sessionDate}} à {{sessionTime}} ({{classGroupName}})' },
    en: { title: '{{studentName}} — {{statusLabel}}', body: '{{sessionTitle}} on {{sessionDate}} at {{sessionTime}} ({{classGroupName}})' },
  },
  'assessment.result_recorded': {
    fr: { title: '{{studentName}} — {{assessmentTitle}}', body: 'Note {{scoreDisplay}} · {{subjectName}}' },
    en: { title: '{{studentName}} — {{assessmentTitle}}', body: 'Score {{scoreDisplay}} · {{subjectName}}' },
  },
  'incident.recorded': {
    fr: { title: '{{studentName}} — {{incidentTitle}}', body: '{{incidentKindLabel}} le {{incidentDate}}. {{incidentDescription}}' },
    en: { title: '{{studentName}} — {{incidentTitle}}', body: '{{incidentKindLabel}} on {{incidentDate}}. {{incidentDescription}}' },
  },
  'assessment.due_soon': {
    fr: { title: '{{assessmentTitle}} à rendre le {{dueDateLabel}}', body: '{{subjectName}} · {{classGroupName}} — à rendre le {{dueDateLabel}}' },
    en: { title: '{{assessmentTitle}} due {{dueDateLabel}}', body: '{{subjectName}} · {{classGroupName}} — due {{dueDateLabel}}' },
  },
  'calendar.event_reminder': {
    fr: { title: 'Rappel : {{eventTitle}}', body: '{{dateRange}} · {{scopeLabel}}' },
    en: { title: 'Reminder: {{eventTitle}}', body: '{{dateRange}} · {{scopeLabel}}' },
  },
  'student_photo.approved': {
    fr: { title: 'Photo approuvée — {{studentName}}', body: 'Le portrait de {{studentName}} est maintenant publié.' },
    en: { title: 'Photo approved — {{studentName}}', body: 'The portrait for {{studentName}} is now published.' },
  },
  'student_photo.rejected': {
    fr: { title: 'Photo non approuvée — {{studentName}}', body: '{{rejectionReason}}' },
    en: { title: 'Photo not approved — {{studentName}}', body: '{{rejectionReason}}' },
  },
  'family_feedback.opened': {
    fr: {
      title: '{{schoolName}} — {{campaignTitle}}',
      body: 'Votre avis est demandé pour {{targetCount}} matière(s) avant le {{closesAtLabel}}.',
      emailHtml: '<p>Votre avis est demandé pour {{targetCount}} matière(s) avant le {{closesAtLabel}}.</p><p><a href="{{feedbackUrl}}">Donner mon avis</a></p>',
    },
    en: {
      title: '{{schoolName}} — {{campaignTitle}}',
      body: 'Your family feedback is requested for {{targetCount}} subject(s) before {{closesAtLabel}}.',
      emailHtml: '<p>Your family feedback is requested for {{targetCount}} subject(s) before {{closesAtLabel}}.</p><p><a href="{{feedbackUrl}}">Submit feedback</a></p>',
    },
  },
  'family_feedback.reminder': {
    fr: {
      title: 'Rappel : {{campaignTitle}}',
      body: 'Il reste {{pendingCount}} questionnaire(s) à remplir avant le {{closesAtLabel}}.',
      emailHtml: '<p>Il reste {{pendingCount}} questionnaire(s) à remplir avant le {{closesAtLabel}}.</p><p><a href="{{feedbackUrl}}">Compléter mon avis</a></p>',
    },
    en: {
      title: 'Reminder: {{campaignTitle}}',
      body: '{{pendingCount}} pending feedback form(s) remaining before {{closesAtLabel}}.',
      emailHtml: '<p>{{pendingCount}} pending feedback form(s) remaining before {{closesAtLabel}}.</p><p><a href="{{feedbackUrl}}">Complete feedback</a></p>',
    },
  },
  'family_feedback.published': {
    fr: { title: 'Avis des familles publiés — {{campaignTitle}}', body: 'Les résultats agrégés de {{targetCount}} évaluation(s) classe/matière sont disponibles.' },
    en: { title: 'Family feedback published — {{campaignTitle}}', body: 'Aggregated results across {{targetCount}} class/subject evaluation(s) are available.' },
  },
  'family_feedback.purge_reminder': {
    fr: { title: 'Les commentaires des familles vont être supprimés', body: 'Les réponses brutes de {{campaignTitle}} seront supprimées le {{purgeAtLabel}}.' },
    en: { title: 'Family feedback comments will be deleted', body: 'Raw answers for {{campaignTitle}} will be deleted on {{purgeAtLabel}}.' },
  },
}

/** Unrendered wording for one school event in one language. */
export function schoolEventTemplate(key: EventNotificationTemplateKey, locale: NotificationLocale): SchoolEventTemplate {
  const text = SCHOOL_EVENT_TEXT[key][locale]
  return {
    title: text.title,
    body: text.body,
    emailSubject: text.title,
    emailHtml: text.emailHtml ?? `<p>${text.body}</p>`,
    smsBody: text.smsBody ?? `${text.title}: ${text.body}`,
  }
}

/** Wording for one school event in one language, with its variables substituted. */
export function renderSchoolEvent(key: EventNotificationTemplateKey, locale: NotificationLocale, variables: Readonly<Record<string, string>>): SchoolEventTemplate {
  const template = schoolEventTemplate(key, locale)
  return {
    title: renderTemplateString(template.title, variables),
    body: renderTemplateString(template.body, variables),
    emailSubject: renderTemplateString(template.emailSubject, variables),
    emailHtml: renderTemplateString(template.emailHtml, variables),
    smsBody: renderTemplateString(template.smsBody, variables),
  }
}

export function isEventNotificationTemplateKey(value: string): value is EventNotificationTemplateKey {
  return (EVENT_NOTIFICATION_TEMPLATE_KEYS as readonly string[]).includes(value)
}
