import { describe, expect, it } from 'bun:test'
import {
  authOtpEmailCopy,
  bilingual,
  conversationMessageAlert,
  EVENT_NOTIFICATION_TEMPLATE_KEYS,
  formatNotificationDueAt,
  INTERNAL_ALERT_TEXT,
  invitationSmsInstruction,
  invitationTemplate,
  NOTIFICATION_LABELS,
  NOTIFICATION_LOCALES,
  NOTIFICATION_TEMPLATE_VARIABLES,
  otpSmsBody,
  renderTemplateString,
  schoolEventTemplate,
  SMS_SEGMENT_BUDGET,
  smsSegments,
  teacherCodeEmailSubject,
  teacherCodeMessage,
  templateVariables,
} from '../src'

/** Typical values, long enough to exercise SMS budgets. */
const SAMPLE_VALUES = {
  schoolName: 'Lycée Sainte-Marie',
  announcementTitle: 'Réunion parents-professeurs',
  announcementBody: 'La réunion aura lieu jeudi à 18 h dans la salle polyvalente.',
  announcementBodyShort: 'La réunion aura lieu jeudi à 18 h.',
  priorityLabel: 'Important',
  studentName: 'Awa Traoré',
  periodName: 'Trimestre 1',
  classGroupName: '6e A',
  status: 'absent',
  statusLabel: 'Absent',
  sessionTitle: 'Mathématiques',
  sessionDate: 'lun. 3 nov. 2026',
  sessionTime: '08:00',
  sessionTimeRange: '08:00–09:00',
  assessmentTitle: 'Contrôle chapitre 3',
  subjectName: 'Mathématiques',
  score: '14',
  maxScore: '20',
  scoreDisplay: '14/20',
  incidentTitle: 'Retard répété',
  incidentDescription: 'Arrivé après la sonnerie trois fois cette semaine.',
  incidentDate: 'lun. 3 nov. 2026',
  incidentKindLabel: 'Incident mineur',
  dueDate: '2026-11-05',
  dueDateLabel: 'jeu. 5 nov. 2026',
  eventTitle: 'Sortie au musée',
  startDate: '2026-11-07',
  endDate: '2026-11-07',
  dateRange: 'sam. 7 nov. 2026',
  scopeLabel: '6e A',
  rejectionReason: 'Le visage n’est pas visible.',
  campaignTitle: 'Avis trimestre 1',
  closesAtLabel: 'ven. 20 nov. 2026',
  targetCount: '8',
  pendingCount: '3',
  purgeAtLabel: 'lun. 1 déc. 2026',
  inviteeName: 'Moussa Diallo',
  inviteUrl: 'https://app.edaya.example/i/abcdef1234',
  expiresAt: '12 déc. 2026',
  actorKind: 'guardian',
} satisfies Record<string, string>

describe('school event catalog', () => {
  for (const key of EVENT_NOTIFICATION_TEMPLATE_KEYS) {
    for (const locale of NOTIFICATION_LOCALES) {
      const template = schoolEventTemplate(key, locale)

      it(`${key}/${locale} has wording for every channel`, () => {
        for (const value of Object.values(template))
          expect(value.trim()).not.toBe('')
      })

      it(`${key}/${locale} uses only declared variables`, () => {
        const declared = new Set<string>(NOTIFICATION_TEMPLATE_VARIABLES[key])
        for (const value of Object.values(template)) {
          for (const variable of templateVariables(value))
            expect(declared.has(variable)).toBe(true)
        }
      })

      it(`${key}/${locale} SMS stays within budget`, () => {
        const sms = renderTemplateString(template.smsBody, SAMPLE_VALUES)
        expect(templateVariables(sms)).toEqual([])
        expect(smsSegments(sms).segments).toBeLessThanOrEqual(SMS_SEGMENT_BUDGET.event)
      })
    }
  }

  it('French and English differ where the event has words', () => {
    expect(schoolEventTemplate('report_card.published', 'fr').title).not.toBe(schoolEventTemplate('report_card.published', 'en').title)
  })

  it('keeps the existing English defaults', () => {
    expect(schoolEventTemplate('attendance.recorded', 'en')).toEqual({
      title: '{{studentName}} — {{statusLabel}}',
      body: '{{sessionTitle}} on {{sessionDate}} at {{sessionTime}} ({{classGroupName}})',
      emailSubject: '{{studentName}} — {{statusLabel}}',
      emailHtml: '<p>{{sessionTitle}} on {{sessionDate}} at {{sessionTime}} ({{classGroupName}})</p>',
      smsBody: '{{studentName}} — {{statusLabel}}: {{sessionTitle}} on {{sessionDate}} at {{sessionTime}} ({{classGroupName}})',
    })
  })
})

describe('invitation catalog', () => {
  for (const locale of NOTIFICATION_LOCALES) {
    it(`${locale} uses only declared variables`, () => {
      const declared = new Set<string>(NOTIFICATION_TEMPLATE_VARIABLES.account_invitation)
      for (const value of Object.values(invitationTemplate(locale))) {
        for (const variable of templateVariables(value))
          expect(declared.has(variable)).toBe(true)
      }
    })

    it(`${locale} SMS with instruction stays within budget`, () => {
      const copy = renderTemplateString(invitationTemplate(locale).smsBody, SAMPLE_VALUES)
      const sms = [SAMPLE_VALUES.schoolName, copy, invitationSmsInstruction(locale, { inviteUrl: SAMPLE_VALUES.inviteUrl, expiresAt: SAMPLE_VALUES.expiresAt })].join(' · ')
      expect(smsSegments(sms).segments).toBeLessThanOrEqual(SMS_SEGMENT_BUDGET.invitation)
    })
  }
})

describe('identity catalog', () => {
  for (const locale of NOTIFICATION_LOCALES) {
    it(`${locale} OTP SMS fits one segment`, () => {
      expect(smsSegments(otpSmsBody(locale, { code: '123456', validityMinutes: 10 })).segments).toBe(SMS_SEGMENT_BUDGET.otp)
    })

    it(`${locale} has auth OTP email copy for every purpose`, () => {
      for (const purpose of ['sign-in', 'email-verification', 'forget-password', 'change-email']) {
        const copy = authOtpEmailCopy(purpose, locale)
        expect(copy.subject).not.toBe('')
        expect(copy.intro).not.toBe('')
      }
    })
  }

  it('keeps the bilingual teacher code wording', () => {
    expect(teacherCodeEmailSubject()).toBe('EDAYA · Code enseignant / Teacher code')
    expect(teacherCodeMessage('ABC123', null)).toBe('EDAYA · Code de connexion enseignant / Teacher sign-in code: ABC123. Expiration / Expiry: sans expiration / no expiry.')
  })
})

describe('internal alerts and labels', () => {
  it('has both languages for every alert and label', () => {
    const entries = [
      ...Object.values(INTERNAL_ALERT_TEXT.conversation),
      ...Object.values(INTERNAL_ALERT_TEXT.teacherCorrection),
      ...Object.values(NOTIFICATION_LABELS.attendanceStatus),
      ...Object.values(NOTIFICATION_LABELS.incidentKind),
      NOTIFICATION_LABELS.wholeSchool,
      NOTIFICATION_LABELS.scoreRecorded,
      NOTIFICATION_LABELS.schoolFallback,
    ]
    for (const entry of entries) {
      expect(entry.fr).not.toBe('')
      expect(entry.en).not.toBe('')
    }
  })

  it('has a conversation alert per language and the bilingual helper', () => {
    expect(conversationMessageAlert('fr')).toEqual({ title: 'EDAYA', body: 'Nouveau message' })
    expect(conversationMessageAlert('en')).toEqual({ title: 'EDAYA', body: 'New message' })
    expect(bilingual({ fr: 'a', en: 'b' })).toBe('a / b')
  })

  it('formats due dates with a time per language', () => {
    expect(formatNotificationDueAt('jeu. 5 nov.', '14:00', 'fr')).toBe('jeu. 5 nov. à 14:00')
    expect(formatNotificationDueAt('Thu 5 Nov', '14:00', 'en')).toBe('Thu 5 Nov at 14:00')
  })
})

describe('sms segments', () => {
  it('counts GSM-7 and UCS-2 bodies', () => {
    expect(smsSegments('a'.repeat(160))).toEqual({ encoding: 'gsm7', length: 160, segments: 1 })
    expect(smsSegments('a'.repeat(161)).segments).toBe(2)
    expect(smsSegments('€').length).toBe(2)
    expect(smsSegments('é'.repeat(10)).encoding).toBe('gsm7')
    expect(smsSegments('ê')).toEqual({ encoding: 'ucs2', length: 1, segments: 1 })
    expect(smsSegments('ê'.repeat(71)).segments).toBe(2)
  })
})
