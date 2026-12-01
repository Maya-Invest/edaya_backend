import { z } from 'zod'
import { familyFeedbackAggregatePayloadSchema } from '../../domain/family-feedback/snapshot'

export const teacherFeedbackSummary = familyFeedbackAggregatePayloadSchema.omit({ questions: true }).extend({
  targetId: z.string(),
  campaignId: z.string(),
  campaignTitle: z.string(),
  academicYearId: z.string(),
  academicPeriodId: z.string().nullable(),
  classGroupId: z.string(),
  classSubjectId: z.string(),
  className: z.string(),
  subjectName: z.string(),
  publishedAt: z.string().datetime(),
})
export const teacherFeedbackSelection = z.object({
  academicYearId: z.string().min(1).optional(),
  classGroupId: z.string().min(1).optional(),
  classSubjectId: z.string().min(1).optional(),
})
export type TeacherFeedbackSelection = z.infer<typeof teacherFeedbackSelection>

export interface TeacherFeedbackSummariesPort {
  list: (schoolId: string, teacherId: string, selection: TeacherFeedbackSelection) => Promise<z.infer<typeof teacherFeedbackSummary>[]>
}
