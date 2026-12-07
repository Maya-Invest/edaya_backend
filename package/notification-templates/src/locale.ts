export const NOTIFICATION_LOCALES = ['fr', 'en'] as const

export type NotificationLocale = typeof NOTIFICATION_LOCALES[number]

/** One value per supported notification language. */
export type Localized<T> = Record<NotificationLocale, T>

/** Intl locale used to format dates and times for each notification language. */
export const INTL_LOCALES: Localized<string> = { fr: 'fr-FR', en: 'en-GB' }

export function isNotificationLocale(value: unknown): value is NotificationLocale {
  return typeof value === 'string' && (NOTIFICATION_LOCALES as readonly string[]).includes(value)
}

/** Joins the French and English forms for messages that are still sent in both languages at once. */
export function bilingual(text: Localized<string>, separator = ' / '): string {
  return `${text.fr}${separator}${text.en}`
}
