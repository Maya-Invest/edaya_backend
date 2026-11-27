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
