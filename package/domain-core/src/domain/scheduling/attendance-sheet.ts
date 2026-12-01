import { z } from 'zod'

import { normalizeDate, parseDomain, zodDate } from '../shared/utils'

/**
 * One attendance call. In session mode it is attached to a lesson session; in daily mode it is the
 * class daily attendance entry for one class group and calendar day. Both follow the same lifecycle.
 */
export enum AttendanceSheetKind {
  Lesson = 'lesson',
  Daily = 'daily',
}

export enum AttendanceSheetStatus {
  Draft = 'draft',
  Submitted = 'submitted',
}

const id = z.string().trim().min(1)

/** What an attendance call is attached to. Shared by every attendance command. */
export const attendanceOccurrenceSchema = z.discriminatedUnion('kind', [
  z.object({ kind: z.literal(AttendanceSheetKind.Lesson), lessonSessionId: id }).strict(),
  z.object({ kind: z.literal(AttendanceSheetKind.Daily), classGroupId: id, date: zodDate() }).strict(),
])

export type AttendanceOccurrence = z.infer<typeof attendanceOccurrenceSchema>

function calendarDay(date: Date): string {
  return normalizeDate(date).toISOString().slice(0, 10)
}

/** Deterministic sheet identity: `lesson:<lessonSessionId>` or `daily:<classGroupId>:<yyyy-mm-dd>`. */
export function attendanceSheetId(occurrence: AttendanceOccurrence): string {
  return occurrence.kind === AttendanceSheetKind.Lesson
    ? `lesson:${occurrence.lessonSessionId}`
    : `daily:${occurrence.classGroupId}:${calendarDay(occurrence.date)}`
}

/**
 * Whether a notification source key refers to this sheet. Keys written before the sheet model
 * hold the bare lesson ID or a legacy daily entry ID (`<class>:<date>` or `daily:<class>:<date>`).
 */
export function attendanceSheetMatchesSourceKey(sheetId: string, sourceKey: string): boolean {
  return sheetId === sourceKey || sheetId === `lesson:${sourceKey}` || sheetId === `daily:${sourceKey}`
}

export const attendanceDraftEntrySchema = z.object({
  studentId: id,
  status: z.enum(['present', 'absent', 'late']),
  notes: z.string().trim().max(20000).nullable().optional(),
  teacherExplanation: z.string().trim().max(20000).nullable().optional(),
}).strict()

export type AttendanceDraftEntry = z.infer<typeof attendanceDraftEntrySchema>

export const attendanceSheetHistoryEntrySchema = z.object({
  at: z.string(),
  subjectId: z.string(),
  action: z.string(),
  payload: z.record(z.unknown()),
})

export const attendanceSheetBaseSchema = z.object({
  id,
  schoolId: id,
  classGroupId: id,
  kind: z.nativeEnum(AttendanceSheetKind),
  lessonSessionId: id.nullable().optional().transform(value => value ?? undefined),
  date: zodDate().transform(normalizeDate),
  status: z.nativeEnum(AttendanceSheetStatus).default(AttendanceSheetStatus.Draft),
  version: z.number().int().nonnegative().default(0),
  draftEntries: z.array(attendanceDraftEntrySchema).max(500).default([]),
  rosterStudentIds: z.array(id).max(500).default([]),
  submittedAt: zodDate().nullable().optional().transform(value => value ?? undefined),
  submittedBy: id.nullable().optional().transform(value => value ?? undefined),
  history: z.array(attendanceSheetHistoryEntrySchema).default([]),
  createdAt: zodDate().default(() => new Date()),
  updatedAt: zodDate().default(() => new Date()),
})

function refineAttendanceSheet(data: z.infer<typeof attendanceSheetBaseSchema>, ctx: z.RefinementCtx) {
  if (data.kind === AttendanceSheetKind.Lesson && !data.lessonSessionId)
    ctx.addIssue({ code: z.ZodIssueCode.custom, message: 'A lesson attendance sheet requires lessonSessionId' })
  if (data.kind === AttendanceSheetKind.Daily && data.lessonSessionId)
    ctx.addIssue({ code: z.ZodIssueCode.custom, message: 'A daily attendance sheet must not reference a lesson session' })
  const expected = data.kind === AttendanceSheetKind.Lesson
    ? data.lessonSessionId && attendanceSheetId({ kind: AttendanceSheetKind.Lesson, lessonSessionId: data.lessonSessionId })
    : attendanceSheetId({ kind: AttendanceSheetKind.Daily, classGroupId: data.classGroupId, date: data.date })
  if (expected && data.id !== expected)
    ctx.addIssue({ code: z.ZodIssueCode.custom, message: `Attendance sheet id must be ${expected}` })
  if (data.status === AttendanceSheetStatus.Submitted && (!data.submittedAt || !data.submittedBy))
    ctx.addIssue({ code: z.ZodIssueCode.custom, message: 'A submitted attendance sheet records who submitted it and when' })
}

export const attendanceSheetSchema = attendanceSheetBaseSchema.superRefine(refineAttendanceSheet)

export type AttendanceSheetData = z.infer<typeof attendanceSheetSchema>
export type AttendanceSheetInput = z.input<typeof attendanceSheetSchema>

export class AttendanceSheet {
  readonly data: AttendanceSheetData

  constructor(args: AttendanceSheetInput) {
    this.data = parseDomain(attendanceSheetSchema, args)
  }

  get id() { return this.data.id }
  get schoolId() { return this.data.schoolId }
  get classGroupId() { return this.data.classGroupId }
  get kind() { return this.data.kind }
  get lessonSessionId() { return this.data.lessonSessionId }
  get date() { return this.data.date }
  get status() { return this.data.status }
  get version() { return this.data.version }
  get draftEntries() { return this.data.draftEntries }
  get rosterStudentIds() { return this.data.rosterStudentIds }
  get submittedAt() { return this.data.submittedAt }
  get submittedBy() { return this.data.submittedBy }
  get history() { return this.data.history }
  get createdAt() { return this.data.createdAt }
  get updatedAt() { return this.data.updatedAt }

  get submitted(): boolean {
    return this.status === AttendanceSheetStatus.Submitted
  }

  get occurrence(): AttendanceOccurrence {
    return this.kind === AttendanceSheetKind.Lesson
      ? { kind: AttendanceSheetKind.Lesson, lessonSessionId: this.lessonSessionId! }
      : { kind: AttendanceSheetKind.Daily, classGroupId: this.classGroupId, date: this.date }
  }

  copyWith(changes: Partial<AttendanceSheetInput>): AttendanceSheet {
    return new AttendanceSheet({ ...this.data, ...changes, updatedAt: changes.updatedAt ?? new Date() })
  }
}
