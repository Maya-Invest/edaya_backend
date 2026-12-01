import type { FamilyFeedbackTemplateQuestion } from './template'
import { z } from 'zod'
import { parseDomain, zodDate } from '../shared/utils'
import {
  FAMILY_FEEDBACK_CANNOT_ASSESS,
  FAMILY_FEEDBACK_COMMENT_MAX_CHARS,
  FAMILY_FEEDBACK_SCORED_VALUES,
} from './catalog'

export const familyFeedbackAnswerSchema = z.union([
  z.literal(FAMILY_FEEDBACK_CANNOT_ASSESS),
  z.number().int().refine(
    value => (FAMILY_FEEDBACK_SCORED_VALUES as readonly number[]).includes(value),
    'answer must be 1-5 or cannot_assess',
  ),
])

export const familyFeedbackAnswersSchema = z.record(
  z.string().trim().min(1),
  familyFeedbackAnswerSchema,
)

export type FamilyFeedbackAnswers = z.infer<typeof familyFeedbackAnswersSchema>

export const familyFeedbackResponseSchema = z.object({
  id: z.string().trim().min(1, 'id must not be blank'),
  schoolId: z.string().trim().min(1, 'schoolId must not be blank'),
  campaignId: z.string().trim().min(1, 'campaignId must not be blank'),
  targetId: z.string().trim().min(1, 'targetId must not be blank'),
  slotId: z.string().trim().min(1, 'slotId must not be blank'),
  answers: familyFeedbackAnswersSchema,
  comment: z.string().trim().min(1).max(FAMILY_FEEDBACK_COMMENT_MAX_CHARS).nullable().optional().transform(v => v === null ? undefined : v),
  createdAt: zodDate().default(() => new Date()),
})

export type FamilyFeedbackResponseData = z.infer<typeof familyFeedbackResponseSchema>
export type FamilyFeedbackResponseInput = z.input<typeof familyFeedbackResponseSchema>

export class FamilyFeedbackResponse {
  readonly data: FamilyFeedbackResponseData

  constructor(args: FamilyFeedbackResponseInput) {
    this.data = parseDomain(familyFeedbackResponseSchema, args)
  }

  get id() { return this.data.id }
  get schoolId() { return this.data.schoolId }
  get campaignId() { return this.data.campaignId }
  get targetId() { return this.data.targetId }
  get slotId() { return this.data.slotId }
  get answers() { return this.data.answers }
  get comment() { return this.data.comment }
  get createdAt() { return this.data.createdAt }
}

export function validateFamilyFeedbackAnswersForQuestions(
  input: unknown,
  questions: readonly Pick<FamilyFeedbackTemplateQuestion, 'id'>[],
): FamilyFeedbackAnswers | null {
  const parsed = familyFeedbackAnswersSchema.safeParse(input)
  if (!parsed.success)
    return null
  const expectedIds = new Set(questions.map(q => q.id))
  const receivedIds = Object.keys(parsed.data)
  if (receivedIds.length !== expectedIds.size)
    return null
  for (const id of expectedIds) {
    if (parsed.data[id] === undefined)
      return null
  }
  return parsed.data
}
