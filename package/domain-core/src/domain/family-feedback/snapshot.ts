import { z } from 'zod'
import { parseDomain, zodDate } from '../shared/utils'
import { FAMILY_FEEDBACK_THEME_DRAFT_MAX_CHARS } from './catalog'

export const familyFeedbackQuestionAggregateSchema = z.object({
  questionId: z.string().trim().min(1, 'questionId must not be blank'),
  questionLabel: z.string().trim().min(1, 'questionLabel must not be blank'),
  suppressed: z.boolean(),
  nScored: z.number().int().nonnegative(),
  nCannotAssess: z.number().int().nonnegative(),
  distribution: z.object({
    1: z.number().int().nonnegative(),
    2: z.number().int().nonnegative(),
    3: z.number().int().nonnegative(),
    4: z.number().int().nonnegative(),
    5: z.number().int().nonnegative(),
  }),
})

export const familyFeedbackAggregatePayloadSchema = z.object({
  eligibleSlotCount: z.number().int().nonnegative(),
  completedSlotCount: z.number().int().nonnegative(),
  responseRate: z.number().min(0).max(1),
  overallSuppressed: z.boolean(),
  questions: z.array(familyFeedbackQuestionAggregateSchema).min(1),
  themes: z.string().trim().min(1).max(FAMILY_FEEDBACK_THEME_DRAFT_MAX_CHARS).nullable().optional().transform(v => v === null ? undefined : v),
})

export type FamilyFeedbackQuestionAggregate = z.infer<typeof familyFeedbackQuestionAggregateSchema>
export type FamilyFeedbackAggregatePayload = z.infer<typeof familyFeedbackAggregatePayloadSchema>

export const familyFeedbackSnapshotSchema = z.object({
  id: z.string().trim().min(1, 'id must not be blank'),
  schoolId: z.string().trim().min(1, 'schoolId must not be blank'),
  campaignId: z.string().trim().min(1, 'campaignId must not be blank'),
  targetId: z.string().trim().min(1, 'targetId must not be blank'),
  teacherId: z.string().trim().min(1, 'teacherId must not be blank'),
  payload: familyFeedbackAggregatePayloadSchema,
  publishedAt: zodDate(),
  publishedByStaffId: z.string().trim().min(1, 'publishedByStaffId must not be blank'),
})

export type FamilyFeedbackSnapshotData = z.infer<typeof familyFeedbackSnapshotSchema>
export type FamilyFeedbackSnapshotInput = z.input<typeof familyFeedbackSnapshotSchema>

export function familyFeedbackSnapshotId(targetId: string): string {
  return `ffsnap:${targetId}`
}

export class FamilyFeedbackSnapshot {
  readonly data: FamilyFeedbackSnapshotData

  constructor(args: FamilyFeedbackSnapshotInput) {
    this.data = parseDomain(familyFeedbackSnapshotSchema, args)
  }

  get id() { return this.data.id }
  get schoolId() { return this.data.schoolId }
  get campaignId() { return this.data.campaignId }
  get targetId() { return this.data.targetId }
  get teacherId() { return this.data.teacherId }
  get payload() { return this.data.payload }
  get publishedAt() { return this.data.publishedAt }
  get publishedByStaffId() { return this.data.publishedByStaffId }
}
