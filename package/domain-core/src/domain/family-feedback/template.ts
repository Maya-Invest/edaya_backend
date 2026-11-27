import { z } from 'zod'
import { parseDomain, zodDate } from '../shared/utils'
import {
  DEFAULT_FAMILY_FEEDBACK_TEMPLATE_DESCRIPTION,
  DEFAULT_FAMILY_FEEDBACK_TEMPLATE_TITLE,
  defaultFamilyFeedbackTemplateQuestions,
  FAMILY_FEEDBACK_MAX_QUESTIONS,
  FAMILY_FEEDBACK_MIN_QUESTIONS,
} from './catalog'

export const familyFeedbackTemplateQuestionSchema = z.object({
  id: z.string().trim().min(1, 'question id must not be blank').max(80),
  label: z.string().trim().min(1, 'question label must not be blank').max(500),
  description: z.string().trim().min(1).max(1000).nullable().optional().transform(v => v === null ? undefined : v),
  order: z.number().int().nonnegative(),
})

export type FamilyFeedbackTemplateQuestion = z.infer<typeof familyFeedbackTemplateQuestionSchema>

const uniqueTemplateQuestionsSchema = z
  .array(familyFeedbackTemplateQuestionSchema)
  .min(FAMILY_FEEDBACK_MIN_QUESTIONS, `At least ${FAMILY_FEEDBACK_MIN_QUESTIONS} question is required`)
  .max(FAMILY_FEEDBACK_MAX_QUESTIONS, `At most ${FAMILY_FEEDBACK_MAX_QUESTIONS} questions are allowed`)
  .refine(
    questions => new Set(questions.map(q => q.id)).size === questions.length,
    'Question IDs within a template must be unique',
  )

export const familyFeedbackTemplateSnapshotSchema = z.object({
  templateId: z.string().trim().min(1, 'templateId must not be blank'),
  title: z.string().trim().min(1, 'title must not be blank').max(200),
  description: z.string().trim().min(1).max(1000).nullable().optional().transform(v => v === null ? undefined : v),
  allowComment: z.boolean().default(false),
  questions: uniqueTemplateQuestionsSchema,
})

export type FamilyFeedbackTemplateSnapshot = z.infer<typeof familyFeedbackTemplateSnapshotSchema>

export const familyFeedbackTemplateSchema = z.object({
  id: z.string().trim().min(1, 'id must not be blank'),
  schoolId: z.string().trim().min(1, 'schoolId must not be blank'),
  title: z.string().trim().min(1, 'title must not be blank').max(200),
  description: z.string().trim().min(1).max(1000).nullable().optional().transform(v => v === null ? undefined : v),
  questions: uniqueTemplateQuestionsSchema,
  allowComment: z.boolean().default(false),
  isDefault: z.boolean().default(false),
  archivedAt: zodDate().nullable().optional().transform(v => v === null ? undefined : v),
  createdAt: zodDate().default(() => new Date()),
  updatedAt: zodDate().default(() => new Date()),
})

export type FamilyFeedbackTemplateData = z.infer<typeof familyFeedbackTemplateSchema>
export type FamilyFeedbackTemplateInput = z.input<typeof familyFeedbackTemplateSchema>

export function defaultFamilyFeedbackTemplateId(schoolId: string): string {
  return `fftpl-default:${schoolId}`
}

export class FamilyFeedbackTemplate {
  readonly data: FamilyFeedbackTemplateData

  constructor(args: FamilyFeedbackTemplateInput) {
    this.data = parseDomain(familyFeedbackTemplateSchema, args)
  }

  get id() { return this.data.id }
  get schoolId() { return this.data.schoolId }
  get title() { return this.data.title }
  get description() { return this.data.description }
  get questions() { return this.data.questions }
  get allowComment() { return this.data.allowComment }
  get isDefault() { return this.data.isDefault }
  get archivedAt() { return this.data.archivedAt }
  get createdAt() { return this.data.createdAt }
  get updatedAt() { return this.data.updatedAt }

  get isArchived() {
    return this.archivedAt !== undefined
  }

  toSnapshot(): FamilyFeedbackTemplateSnapshot {
    return familyFeedbackTemplateSnapshotSchema.parse({
      templateId: this.id,
      title: this.title,
      description: this.description,
      allowComment: this.allowComment,
      questions: [...this.questions]
        .sort((a, b) => a.order - b.order)
        .map(q => ({
          id: q.id,
          label: q.label,
          ...(q.description ? { description: q.description } : {}),
          order: q.order,
        })),
    })
  }

  copyWith(changes: Partial<FamilyFeedbackTemplateInput>): FamilyFeedbackTemplate {
    return new FamilyFeedbackTemplate({ ...this.data, ...changes, updatedAt: changes.updatedAt ?? new Date() })
  }
}

export function createDefaultFamilyFeedbackTemplate(schoolId: string, id = defaultFamilyFeedbackTemplateId(schoolId)): FamilyFeedbackTemplate {
  return new FamilyFeedbackTemplate({
    id,
    schoolId,
    title: DEFAULT_FAMILY_FEEDBACK_TEMPLATE_TITLE,
    description: DEFAULT_FAMILY_FEEDBACK_TEMPLATE_DESCRIPTION,
    questions: defaultFamilyFeedbackTemplateQuestions('fr'),
    allowComment: false,
    isDefault: true,
  })
}
