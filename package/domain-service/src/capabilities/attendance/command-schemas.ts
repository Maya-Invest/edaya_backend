import { AttendanceJustificationStatus } from '@edaya/core'
import { z } from 'zod'
import { field } from '../shared/command-schema-fields'

/** Command input schemas for this capability; the API names them for OpenAPI. */

export const requestAttendanceJustificationInputSchema = z.object({
  studentId: field.id(),
  attendanceId: field.id(),
  reason: field.text(),
})

export const reviewAttendanceJustificationInputSchema = z.object({
  studentId: field.id(),
  attendanceId: field.id().optional(),
  lessonSessionId: field.id().optional(),
  assessmentId: field.id().optional(),
  decision: z.union([
    z.literal(AttendanceJustificationStatus.Excused),
    z.literal(AttendanceJustificationStatus.Rejected),
  ]),
  reason: field.text(),
  notes: z.string().nullable().optional(),
  reviewedAt: field.optionalDate(),
}).refine(input => [input.attendanceId, input.lessonSessionId, input.assessmentId].filter(Boolean).length === 1, { message: 'Exactly one attendance anchor is required' })
