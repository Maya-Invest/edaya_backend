import { AttendanceJustificationStatus, AttendanceStatus, zodDate } from '@edaya/core'
import { z } from 'zod'
import { field } from '../shared/command-schema-fields'

/** Command input schemas for this capability; the API names them for OpenAPI. */

export const attendanceByStudentSchema = z.record(field.id(), field.enumValue(AttendanceStatus))

export const requestAttendanceJustificationInputSchema = z.object({
  studentId: field.id(),
  attendanceId: field.id(),
  reason: field.text(),
})

// Staff record a mark against an occurrence; the service resolves the school and attendance sheet.
export const attendanceMarkFields = {
  id: field.id(),
  studentId: field.id(),
  status: z.nativeEnum(AttendanceStatus),
  createdAt: zodDate().optional(),
}

export const recordAttendanceInputSchema = z.object({
  ...attendanceMarkFields,
  lessonSessionId: field.id(),
})

export const recordDailyAttendanceInputSchema = z.object({
  ...attendanceMarkFields,
  classGroupId: field.id(),
  date: zodDate(),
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

export const recordLessonSessionAttendanceInputSchema = z.object({
  lessonSessionId: field.id(),
  attendanceByStudent: attendanceByStudentSchema,
  createdAt: field.optionalDate(),
})

export const recordClassDailyAttendanceInputSchema = z.object({
  classGroupId: field.id(),
  date: field.date(),
  attendanceByStudent: attendanceByStudentSchema,
  createdAt: field.optionalDate(),
})
