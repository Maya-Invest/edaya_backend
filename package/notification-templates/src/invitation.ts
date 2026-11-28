import type { Localized, NotificationLocale } from './locale'
import { escapeHtml, renderTemplateString } from './render'

/** School-facing invitation copy. Variables: see `NOTIFICATION_TEMPLATE_VARIABLES.account_invitation`. */
export interface InvitationTemplate {
  emailSubject: string
  emailHtml: string
  smsBody: string
}

const INVITATION_TEXT: Localized<InvitationTemplate> = {
  fr: {
    emailSubject: 'Invitation à rejoindre {{schoolName}} sur EDaya',
    emailHtml: '<p>{{inviteeName}} · {{schoolName}}</p>',
    smsBody: '{{inviteeName}}',
  },
  en: {
    emailSubject: 'You\'re invited to join {{schoolName}} on EDaya',
    emailHtml: '<p>{{inviteeName}} · {{schoolName}}</p>',
    smsBody: '{{inviteeName}}',
  },
}

const INVITATION_INSTRUCTIONS = {
  emailCta: { fr: 'Accepter l’invitation', en: 'Accept invitation' },
  emailExpiry: { fr: 'Valable jusqu’au {{expiresAt}}.', en: 'Valid until {{expiresAt}}.' },
  emailText: {
    fr: 'Ouvrez ce lien pour accepter votre invitation : {{inviteUrl}}. Valable jusqu’au {{expiresAt}}.',
    en: 'Open this link to accept your invitation: {{inviteUrl}}. Valid until {{expiresAt}}.',
  },
  sms: {
    fr: 'Ouvrez votre invitation EDaya : {{inviteUrl}} (valable jusqu’au {{expiresAt}}).',
    en: 'Open your EDaya invitation: {{inviteUrl}} (valid until {{expiresAt}}).',
  },
} as const satisfies Record<string, Localized<string>>

/** Unrendered invitation copy in one language. */
export function invitationTemplate(locale: NotificationLocale): InvitationTemplate {
  return INVITATION_TEXT[locale]
}

export interface InvitationLink {
  inviteUrl: string
  expiresAt: string
}

/** Call-to-action wording the email adapter appends after the invitation copy. HTML values are escaped. */
export function invitationEmailInstructions(locale: NotificationLocale, link: InvitationLink): { ctaLabel: string, expiryHtml: string, text: string } {
  return {
    ctaLabel: INVITATION_INSTRUCTIONS.emailCta[locale],
    expiryHtml: renderTemplateString(INVITATION_INSTRUCTIONS.emailExpiry[locale], { expiresAt: escapeHtml(link.expiresAt) }),
    text: renderTemplateString(INVITATION_INSTRUCTIONS.emailText[locale], { ...link }),
  }
}

/** Instruction the SMS adapter appends after the invitation copy. */
export function invitationSmsInstruction(locale: NotificationLocale, link: InvitationLink): string {
  return renderTemplateString(INVITATION_INSTRUCTIONS.sms[locale], { ...link })
}
