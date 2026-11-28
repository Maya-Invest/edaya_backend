import type { Localized, NotificationLocale } from './locale'

/** Inbox and push alerts for internal business processes. These use the inbox and push channels only. */

const CONVERSATION_MESSAGE = {
  title: { fr: 'EDAYA', en: 'EDAYA' },
  body: { fr: 'Nouveau message', en: 'New message' },
} as const satisfies Record<string, Localized<string>>

export type TeacherCorrectionAction = 'requested' | 'revised' | 'approved' | 'rejected'

const TEACHER_CORRECTION_TITLES: Record<TeacherCorrectionAction, Localized<string>> = {
  requested: { fr: 'Correction à examiner', en: 'Correction to review' },
  revised: { fr: 'Demande de correction révisée', en: 'Correction request revised' },
  approved: { fr: 'Correction approuvée', en: 'Correction approved' },
  rejected: { fr: 'Correction refusée', en: 'Correction rejected' },
}

export function conversationMessageAlert(locale: NotificationLocale): { title: string, body: string } {
  return { title: CONVERSATION_MESSAGE.title[locale], body: CONVERSATION_MESSAGE.body[locale] }
}

/** Body variables: class group name and the correction reason (both user-authored). */
export function teacherCorrectionAlert(action: TeacherCorrectionAction, locale: NotificationLocale, values: { classGroupName: string, reason: string }): { title: string, body: string } {
  return { title: TEACHER_CORRECTION_TITLES[action][locale], body: `${values.classGroupName} · ${values.reason}` }
}

/** Raw alert wording, exposed for catalog completeness tests. */
export const INTERNAL_ALERT_TEXT = { conversation: CONVERSATION_MESSAGE, teacherCorrection: TEACHER_CORRECTION_TITLES }
