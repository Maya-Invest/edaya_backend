export const FAMILY_FEEDBACK_SCORED_VALUES = [1, 2, 3, 4, 5] as const
export type FamilyFeedbackScoredValue = typeof FAMILY_FEEDBACK_SCORED_VALUES[number]
export const FAMILY_FEEDBACK_CANNOT_ASSESS = 'cannot_assess' as const
export type FamilyFeedbackAnswer = FamilyFeedbackScoredValue | typeof FAMILY_FEEDBACK_CANNOT_ASSESS

export const FAMILY_FEEDBACK_MIN_QUESTIONS = 1
export const FAMILY_FEEDBACK_MAX_QUESTIONS = 20
export const FAMILY_FEEDBACK_COMMENT_MAX_CHARS = 2000
export const FAMILY_FEEDBACK_THEME_DRAFT_MAX_CHARS = 8000
export const FAMILY_FEEDBACK_SCORED_SUBJECT_THRESHOLD = 10
export const FAMILY_FEEDBACK_RETENTION_MS = 90 * 24 * 60 * 60 * 1000
export const FAMILY_FEEDBACK_PURGE_WARN_MS = 14 * 24 * 60 * 60 * 1000
export const FAMILY_FEEDBACK_FINAL_REMINDER_MS = 48 * 60 * 60 * 1000

export type FamilyFeedbackLocale = 'fr' | 'en'

export const DEFAULT_FAMILY_FEEDBACK_TEMPLATE_TITLE = 'Évaluation standard des familles'
export const DEFAULT_FAMILY_FEEDBACK_TEMPLATE_DESCRIPTION = 'Questionnaire standard sur la communication, la clarté, le soutien et l’expérience de l’élève.'

export interface DefaultFamilyFeedbackQuestionSeed {
  id: string
  label: string
  description?: string
  order: number
}

export function defaultFamilyFeedbackTemplateQuestions(locale: FamilyFeedbackLocale = 'fr'): DefaultFamilyFeedbackQuestionSeed[] {
  if (locale === 'en') {
    return [
      {
        id: 'communication',
        label: 'Communication with the family',
        description: 'Information shared, follow-up, and availability regarding the student.',
        order: 1,
      },
      {
        id: 'clarity',
        label: 'Clarity of expectations and coursework',
        description: 'Clarity of instructions, homework, and academic expectations in this subject.',
        order: 2,
      },
      {
        id: 'support',
        label: 'Support provided to the student',
        description: 'Help and guidance perceived by the family when the student needs support.',
        order: 3,
      },
      {
        id: 'student_experience',
        label: 'Student experience in this subject',
        description: 'Overall learning experience as observed by the family or shared by the student.',
        order: 4,
      },
    ]
  }
  return [
    {
      id: 'communication',
      label: 'Communication avec la famille',
      description: 'Qualité des informations, retours et disponibilité concernant l’élève.',
      order: 1,
    },
    {
      id: 'clarity',
      label: 'Clarté des attentes et du travail demandé',
      description: 'Lisibilité des consignes, devoirs et objectifs dans cette matière.',
      order: 2,
    },
    {
      id: 'support',
      label: 'Soutien apporté à l’élève',
      description: 'Accompagnement perçu par la famille lorsque l’élève rencontre des difficultés.',
      order: 3,
    },
    {
      id: 'student_experience',
      label: 'Expérience de l’élève dans la matière',
      description: 'Ressenti général observé par la famille ou exprimé par l’élève.',
      order: 4,
    },
  ]
}

const SCALE_LABELS: Record<FamilyFeedbackLocale, Record<FamilyFeedbackAnswer, string>> = {
  fr: {
    1: 'Très insatisfait',
    2: 'Insatisfait',
    3: 'Neutre',
    4: 'Satisfait',
    5: 'Très satisfait',
    cannot_assess: 'Je ne peux pas évaluer',
  },
  en: {
    1: 'Very dissatisfied',
    2: 'Dissatisfied',
    3: 'Neutral',
    4: 'Satisfied',
    5: 'Very satisfied',
    cannot_assess: 'Cannot assess',
  },
}

const SCALE_HELPER: Record<FamilyFeedbackLocale, string> = {
  fr: 'Choisissez « Je ne peux pas évaluer » si la famille n’a pas assez d’éléments sur ce point.',
  en: 'Choose “Cannot assess” if the family has not seen enough to judge on this point.',
}

const COMMENT_PROMPT: Record<FamilyFeedbackLocale, string> = {
  fr: 'Souhaitez-vous ajouter un commentaire ? Il sera lu uniquement par un modérateur habilité, jamais par l’enseignant(e) concerné(e). N’indiquez pas de noms d’autres élèves.',
  en: 'Would you like to add a comment? Only an authorized moderator will read it, never the evaluated teacher. Do not name other students.',
}

const CONFIDENTIALITY_NOTICE: Record<FamilyFeedbackLocale, string> = {
  fr: 'Les réponses sont confidentielles et agrégées, pas anonymes. L’enseignant(e) concerné(e) ne verra ni qui a répondu ni les réponses individuelles.',
  en: 'Responses are confidential and aggregated, not anonymous. The evaluated teacher will never see who answered or individual responses.',
}

export function familyFeedbackScaleLabels(locale: FamilyFeedbackLocale): Record<FamilyFeedbackAnswer, string> {
  return SCALE_LABELS[locale]
}

export function familyFeedbackQuestionnaireCopy(locale: FamilyFeedbackLocale) {
  return {
    confidentialityNotice: CONFIDENTIALITY_NOTICE[locale],
    scaleHelper: SCALE_HELPER[locale],
    scaleLabels: SCALE_LABELS[locale],
    commentPrompt: COMMENT_PROMPT[locale],
  }
}

export function isFamilyFeedbackAnswer(value: unknown): value is FamilyFeedbackAnswer {
  return value === FAMILY_FEEDBACK_CANNOT_ASSESS || (typeof value === 'number' && (FAMILY_FEEDBACK_SCORED_VALUES as readonly number[]).includes(value))
}
