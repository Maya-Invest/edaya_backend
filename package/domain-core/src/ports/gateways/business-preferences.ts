import type { PhoneMethod } from './messaging-delivery'

export interface BusinessProfileScope {
  schoolId: string
  kind: 'teacher' | 'guardian'
  profileId: string
  subjectId: string
}
export interface BusinessPreferences {
  locale?: 'fr' | 'en'
  emailSource: 'use_sign_in' | 'custom'
  phoneSource: 'use_sign_in' | 'custom'
  customEmail: string | null
  customPhone: string | null
  emailEnabled: boolean
  phoneEnabled: boolean
  pushEnabled: boolean
  phoneMethod: PhoneMethod | 'school_default'
}
export interface BusinessPreferencesRepository {
  get: (scope: BusinessProfileScope) => Promise<BusinessPreferences | undefined>
  save: (scope: BusinessProfileScope, preferences: BusinessPreferences, changed?: Partial<BusinessPreferences>) => Promise<void>
  reserve: (scope: BusinessProfileScope, kind: 'email' | 'phone', value: string, challenge: string, digest: string) => Promise<boolean>
  confirm: (scope: BusinessProfileScope, challenge: string, digest: string) => Promise<{ kind: 'email' | 'phone', value: string } | undefined>
}

/** School-side copy of each account's notification language, published by Identity. */
export interface AccountNotificationLocaleRepository {
  /** Explicit account choices. A subject missing from the result inherits the sending school's default. */
  get: (subjectIds: readonly string[]) => Promise<Map<string, 'fr' | 'en'>>
  /** Stores the choice unless a newer version is already stored; `null` returns the account to the school default. */
  set: (subjectId: string, locale: 'fr' | 'en' | null, version: number) => Promise<boolean>
}
