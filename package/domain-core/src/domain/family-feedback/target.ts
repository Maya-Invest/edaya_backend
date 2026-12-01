import { z } from 'zod'
import { parseDomain, zodDate } from '../shared/utils'
import { FAMILY_FEEDBACK_THEME_DRAFT_MAX_CHARS } from './catalog'

export const familyFeedbackTargetSchema = z.object({
  id: z.string().trim().min(1, 'id must not be blank'),
  schoolId: z.string().trim().min(1, 'schoolId must not be blank'),
  campaignId: z.string().trim().min(1, 'campaignId must not be blank'),
  classGroupId: z.string().trim().min(1, 'classGroupId must not be blank'),
  classSubjectId: z.string().trim().min(1, 'classSubjectId must not be blank'),
  teacherAssignmentId: z.string().trim().min(1, 'teacherAssignmentId must not be blank'),
  teacherId: z.string().trim().min(1, 'teacherId must not be blank'),
  subjectId: z.string().trim().min(1, 'subjectId must not be blank'),
  classNameSnapshot: z.string().trim().min(1, 'classNameSnapshot must not be blank'),
  subjectNameSnapshot: z.string().trim().min(1, 'subjectNameSnapshot must not be blank'),
  teacherNameSnapshot: z.string().trim().min(1, 'teacherNameSnapshot must not be blank'),
  themeDraft: z.string().trim().min(1).max(FAMILY_FEEDBACK_THEME_DRAFT_MAX_CHARS).nullable().optional().transform(v => v === null ? undefined : v),
  createdAt: zodDate().default(() => new Date()),
})

export type FamilyFeedbackTargetData = z.infer<typeof familyFeedbackTargetSchema>
export type FamilyFeedbackTargetInput = z.input<typeof familyFeedbackTargetSchema>

export function familyFeedbackTargetId(campaignId: string, teacherAssignmentId: string): string {
  return `fft:${campaignId}:${teacherAssignmentId}`
}

export class FamilyFeedbackTarget {
  readonly data: FamilyFeedbackTargetData

  constructor(args: FamilyFeedbackTargetInput) {
    this.data = parseDomain(familyFeedbackTargetSchema, args)
  }

  get id() { return this.data.id }
  get schoolId() { return this.data.schoolId }
  get campaignId() { return this.data.campaignId }
  get classGroupId() { return this.data.classGroupId }
  get classSubjectId() { return this.data.classSubjectId }
  get teacherAssignmentId() { return this.data.teacherAssignmentId }
  get teacherId() { return this.data.teacherId }
  get subjectId() { return this.data.subjectId }
  get classNameSnapshot() { return this.data.classNameSnapshot }
  get subjectNameSnapshot() { return this.data.subjectNameSnapshot }
  get teacherNameSnapshot() { return this.data.teacherNameSnapshot }
  get themeDraft() { return this.data.themeDraft }
  get createdAt() { return this.data.createdAt }

  copyWith(changes: Partial<FamilyFeedbackTargetInput>): FamilyFeedbackTarget {
    return new FamilyFeedbackTarget({ ...this.data, ...changes })
  }
}
