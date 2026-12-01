import { z } from 'zod'
import { zodDate } from '../shared/utils'
import { assessmentAttachmentSchema } from './assessment'

const id = z.string().trim().min(1)

/**
 * Edits an assessment's wording, scoring and timing. Omitted fields keep their value and `null` clears an optional one.
 * The kind, the class, the period and the marks state stay as created; marks change only through the marks commands.
 */
export const updateAssessmentSchema = z.object({
  assessmentId: id,
  classSubjectId: id.optional(),
  title: z.string().trim().min(1).optional(),
  description: z.string().trim().min(1).nullable().optional(),
  maxScore: z.number().finite().positive().optional(),
  coefficient: z.number().finite().positive().optional(),
  attachments: z.array(assessmentAttachmentSchema).optional(),
  lessonSessionId: id.nullable().optional(),
  startsAt: zodDate().nullable().optional(),
  endsAt: zodDate().nullable().optional(),
  dueAt: zodDate().nullable().optional(),
}).strict()

export const removeAssessmentSchema = z.object({ assessmentId: id }).strict()

export type UpdateAssessmentInput = z.input<typeof updateAssessmentSchema>
export type RemoveAssessmentInput = z.input<typeof removeAssessmentSchema>
