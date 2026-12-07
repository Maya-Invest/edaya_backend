import type { Localized, NotificationLocale } from './locale'
import { bilingual } from './locale'
import { renderTemplateString } from './render'

/** Identity OTP code sent through the OTP email and phone ports. */
const OTP_CODE = {
  emailSubject: { fr: 'Votre code de vérification EDAYA', en: 'Your EDAYA verification code' },
  emailValidity: { fr: 'Votre code est valable {{validityMinutes}} minutes.', en: 'Your code is valid for {{validityMinutes}} minutes.' },
  sms: {
    fr: 'Votre code de verification EDAYA est {{code}}. Valable {{validityMinutes}} minutes. Utilisez le dernier code recu.',
    en: 'Your EDAYA verification code is {{code}}. Valid for {{validityMinutes}} minutes. Use the most recent code.',
  },
} as const satisfies Record<string, Localized<string>>

export interface OtpCodeValues {
  code: string
  validityMinutes: number
}

export function otpEmailCopy(locale: NotificationLocale, values: OtpCodeValues): { subject: string, validity: string } {
  return {
    subject: OTP_CODE.emailSubject[locale],
    validity: renderTemplateString(OTP_CODE.emailValidity[locale], { validityMinutes: String(values.validityMinutes) }),
  }
}

export function otpSmsBody(locale: NotificationLocale, values: OtpCodeValues): string {
  return renderTemplateString(OTP_CODE.sms[locale], { code: values.code, validityMinutes: String(values.validityMinutes) })
}

export type AuthOtpPurpose = 'sign-in' | 'email-verification' | 'forget-password' | 'change-email'

export interface AuthOtpEmailCopy {
  subject: string
  /** Line shown before the code. */
  intro: string
  /** Optional line shown after the code. */
  outro?: string
}

const AUTH_OTP_EMAIL: Record<AuthOtpPurpose | 'fallback', Localized<AuthOtpEmailCopy>> = {
  'sign-in': {
    fr: {
      subject: 'Votre code de connexion EDAYA',
      intro: 'Utilisez ce code pour vous connecter à EDAYA :',
      outro: 'Ce code expire bientôt. Si vous ne l’avez pas demandé, vous pouvez ignorer cet e-mail.',
    },
    en: {
      subject: 'Your EDAYA sign-in code',
      intro: 'Use this code to sign in to EDAYA:',
      outro: 'This code expires shortly. If you did not request it, you can ignore this email.',
    },
  },
  'email-verification': {
    fr: { subject: 'Vérifiez votre e-mail EDAYA', intro: 'Utilisez ce code pour vérifier votre adresse e-mail :' },
    en: { subject: 'Verify your EDAYA email', intro: 'Use this code to verify your email address:' },
  },
  'forget-password': {
    fr: { subject: 'Réinitialisez votre mot de passe EDAYA', intro: 'Utilisez ce code pour réinitialiser votre mot de passe :' },
    en: { subject: 'Reset your EDAYA password', intro: 'Use this code to reset your password:' },
  },
  'change-email': {
    fr: { subject: 'Confirmez votre nouvel e-mail EDAYA', intro: 'Utilisez ce code pour confirmer votre nouvelle adresse e-mail :' },
    en: { subject: 'Confirm your new EDAYA email', intro: 'Use this code to confirm your new email address:' },
  },
  'fallback': {
    fr: { subject: 'Votre code de vérification EDAYA', intro: '' },
    en: { subject: 'Your EDAYA verification code', intro: '' },
  },
}

export function authOtpEmailCopy(purpose: string, locale: NotificationLocale): AuthOtpEmailCopy {
  const entry = AUTH_OTP_EMAIL[purpose as AuthOtpPurpose] ?? AUTH_OTP_EMAIL.fallback
  return entry[locale]
}

const VERIFICATION_LINK_EMAIL = {
  subject: { fr: 'Vérifiez votre adresse e-mail EDAYA', en: 'Verify your EDAYA email address' },
  greeting: { fr: 'Bonjour {{displayName}},', en: 'Hello {{displayName}},' },
  intro: {
    fr: 'Confirmez votre adresse e-mail pour terminer la création de votre compte EDAYA.',
    en: 'Confirm your email address to finish creating your EDAYA account.',
  },
  cta: { fr: 'Vérifier mon e-mail', en: 'Verify my email' },
  copyLink: { fr: 'Ou copiez ce lien dans votre navigateur :', en: 'Or copy this link into your browser:' },
} as const satisfies Record<string, Localized<string>>

export function verificationLinkEmailCopy(locale: NotificationLocale, displayName?: string): { subject: string, greeting?: string, intro: string, cta: string, copyLink: string } {
  const name = displayName?.trim()
  return {
    subject: VERIFICATION_LINK_EMAIL.subject[locale],
    ...(name ? { greeting: renderTemplateString(VERIFICATION_LINK_EMAIL.greeting[locale], { displayName: name }) } : {}),
    intro: VERIFICATION_LINK_EMAIL.intro[locale],
    cta: VERIFICATION_LINK_EMAIL.cta[locale],
    copyLink: VERIFICATION_LINK_EMAIL.copyLink[locale],
  }
}

const TEACHER_CODE = {
  subject: { fr: 'Code enseignant', en: 'Teacher code' },
  signInCode: { fr: 'Code de connexion enseignant', en: 'Teacher sign-in code' },
  expiry: { fr: 'Expiration', en: 'Expiry' },
  noExpiry: { fr: 'sans expiration', en: 'no expiry' },
} as const satisfies Record<string, Localized<string>>

/** Teacher quick sign-in codes are still sent in French and English together. */
export function teacherCodeEmailSubject(): string {
  return `EDAYA · ${bilingual(TEACHER_CODE.subject)}`
}

export function teacherCodeMessage(code: string, expiresAtIso: string | null): string {
  const end = expiresAtIso ?? bilingual(TEACHER_CODE.noExpiry)
  return `EDAYA · ${bilingual(TEACHER_CODE.signInCode)}: ${code}. ${bilingual(TEACHER_CODE.expiry)}: ${end}.`
}
