import { z } from 'zod'

const id = z.string().trim().min(1)

/**
 * Edits how a lesson is labelled and which class subject it teaches. Timing changes go through
 * `rescheduleOccurrence`, cancellation through `cancelLessonSession` and lesson notes through the logbook commands.
 */
export const updateLessonSessionSchema = z.object({
  lessonSessionId: id,
  displayLabel: z.string().trim().min(1).optional(),
  classSubjectId: id.optional(),
}).strict()

export type UpdateLessonSessionInput = z.input<typeof updateLessonSessionSchema>
