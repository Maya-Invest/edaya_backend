import type { ResourceAccessScope } from './resource-access-scope'
import { z } from 'zod'

export const staffFeedbackOptionsInput = z.object({
  academicYearId: z.string().min(1),
  q: z.string().trim().max(200).optional(),
})
export type StaffFeedbackOptionsInput = z.infer<typeof staffFeedbackOptionsInput>

export const feedbackTemplateChoice = z.object({
  id: z.string(),
  title: z.string(),
  description: z.string().nullable(),
  questionCount: z.number().int().nonnegative(),
  allowComment: z.boolean(),
  isDefault: z.boolean(),
})

export const feedbackClassGroupChoice = z.object({
  id: z.string(),
  name: z.string(),
  gradeLevelId: z.string().nullable(),
  subjectTeacherCount: z.number().int().nonnegative(),
  activeStudentCount: z.number().int().nonnegative(),
})

export const staffFeedbackOptionsPage = z.object({
  templates: z.array(feedbackTemplateChoice),
  classGroups: z.array(feedbackClassGroupChoice),
})

export type StaffFeedbackOptionScopes = Partial<Record<'classGroups' | 'classSubjects' | 'teacherAssignments' | 'teachers' | 'enrollments', ResourceAccessScope>>

export interface StaffFeedbackOptionsPort {
  page: (schoolId: string, input: StaffFeedbackOptionsInput, scopes: StaffFeedbackOptionScopes) => Promise<z.infer<typeof staffFeedbackOptionsPage>>
}
