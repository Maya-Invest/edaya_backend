import { calendarEventSchema, scheduleSchema } from '@edaya/core'
import { z } from 'zod'
import { field, objectFromSchema } from '../shared/command-schema-fields'

/** Command input schemas for this capability; the API names them for OpenAPI. */

export const createScheduleInputSchema = objectFromSchema(scheduleSchema)

export const saveScheduleInputSchema = z.object({
  schedule: objectFromSchema(scheduleSchema),
  materialize: z.boolean().optional(),
})

export const materializeScheduleInputSchema = z.object({
  scheduleId: field.id(),
})

export const createCalendarEventInputSchema = objectFromSchema(calendarEventSchema)

export const cancelLessonSessionInputSchema = z.object({
  lessonSessionId: field.id(),
})

export const rescheduleOccurrenceInputSchema = z.object({
  lessonSessionId: field.id().optional(),
  startsAt: field.date(),
  endsAt: field.date(),
})
