import { z } from 'zod'

import { parseDomain, zodDate } from '../shared/utils'

export enum AttendanceStatus {
  Present = 'present',
  Absent = 'absent',
  Late = 'late',
}

export enum AttendanceJustificationStatus {
  None = 'none',
  Pending = 'pending',
  Excused = 'excused',
  Rejected = 'rejected',
}

export const attendanceRecordBaseSchema = z.object({
  id: z.string().trim().min(1, 'id must not be blank'),
  schoolId: z.string().trim().min(1, 'schoolId must not be blank'),
  sheetId: z.string().trim().min(1, 'sheetId must not be blank'),
  studentId: z.string().trim().min(1, 'studentId must not be blank'),
  status: z.nativeEnum(AttendanceStatus),
  justificationStatus: z.nativeEnum(AttendanceJustificationStatus).default(AttendanceJustificationStatus.None),
  reason: z.string().trim().min(1, 'reason must not be blank').nullable().optional().transform(v => v === null ? undefined : v),
  notes: z.string().trim().min(1, 'notes must not be blank').nullable().optional().transform(v => v === null ? undefined : v),
  justifiedAt: zodDate().nullable().optional().transform(v => v === null ? undefined : v),
  justifiedByStaffId: z.string().trim().min(1, 'justifiedByStaffId must not be blank').nullable().optional().transform(v => v === null ? undefined : v),
  correctedAt: zodDate().nullable().optional().transform(v => v === null ? undefined : v),
  correctedByStaffId: z.string().trim().min(1, 'correctedByStaffId must not be blank').nullable().optional().transform(v => v === null ? undefined : v),
  createdBy: z.string().trim().min(1, 'createdBy must not be blank').nullable().optional().transform(v => v === null ? undefined : v),
  createdAt: zodDate().default(() => new Date()),
  updatedAt: zodDate().default(() => new Date()),
})

function refineAttendanceRecord(
  data: {
    status?: AttendanceStatus
    justificationStatus?: AttendanceJustificationStatus
    justifiedByStaffId?: string
    justifiedAt?: Date
    correctedAt?: Date
    correctedByStaffId?: string
  },
  ctx: z.RefinementCtx,
) {
  if (data.justifiedByStaffId && !data.justifiedAt) {
    ctx.addIssue({
      code: z.ZodIssueCode.custom,
      message: 'justifiedAt is required when justifiedByStaffId is provided',
    })
  }
  if ((data.correctedAt && !data.correctedByStaffId) || (!data.correctedAt && data.correctedByStaffId)) {
    ctx.addIssue({
      code: z.ZodIssueCode.custom,
      message: 'correctedAt and correctedByStaffId must be provided together',
    })
  }
  if (
    data.justificationStatus !== AttendanceJustificationStatus.None
    && data.status === AttendanceStatus.Present
  ) {
    ctx.addIssue({
      code: z.ZodIssueCode.custom,
      message: 'present attendance must not carry an absence justification',
    })
  }
  if (
    (data.justificationStatus === AttendanceJustificationStatus.Excused
      || data.justificationStatus === AttendanceJustificationStatus.Rejected)
    && (!data.justifiedAt || !data.justifiedByStaffId)
  ) {
    ctx.addIssue({
      code: z.ZodIssueCode.custom,
      message: 'reviewed justifications must identify the reviewing staff member and time',
    })
  }
}

export const attendanceRecordSchema = attendanceRecordBaseSchema.superRefine(refineAttendanceRecord)

export type AttendanceRecordData = z.infer<typeof attendanceRecordSchema>
export type AttendanceRecordInput = z.input<typeof attendanceRecordSchema>

export const attendanceRecordCreateSchema = attendanceRecordBaseSchema.omit({ createdAt: true, updatedAt: true }).superRefine(refineAttendanceRecord)
export const attendanceRecordUpdateSchema = attendanceRecordBaseSchema.partial().required({ id: true }).superRefine(refineAttendanceRecord)

/**
 * One student's mark on an attendance sheet (a lesson call or a class daily entry).
 * Unique per sheet and student; the sheet carries the occurrence, class group and date.
 */
export class AttendanceRecord {
  readonly data: AttendanceRecordData

  constructor(args: AttendanceRecordInput) {
    this.data = parseDomain(attendanceRecordSchema, args)
  }

  get id() { return this.data.id }
  get schoolId() { return this.data.schoolId }
  get sheetId() { return this.data.sheetId }
  get studentId() { return this.data.studentId }
  get status() { return this.data.status }
  get justificationStatus() { return this.data.justificationStatus }
  get reason() { return this.data.reason }
  get notes() { return this.data.notes }
  get justifiedAt() { return this.data.justifiedAt }
  get justifiedByStaffId() { return this.data.justifiedByStaffId }
  get correctedAt() { return this.data.correctedAt }
  get correctedByStaffId() { return this.data.correctedByStaffId }
  get createdBy() { return this.data.createdBy }
  get createdAt() { return this.data.createdAt }
  get updatedAt() { return this.data.updatedAt }

  copyWith(changes: Partial<AttendanceRecordInput>): AttendanceRecord {
    return new AttendanceRecord({
      id: this.id,
      schoolId: this.schoolId,
      sheetId: this.sheetId,
      studentId: this.studentId,
      status: this.status,
      justificationStatus: this.justificationStatus,
      reason: this.reason,
      notes: this.notes,
      justifiedAt: this.justifiedAt,
      justifiedByStaffId: this.justifiedByStaffId,
      correctedAt: this.correctedAt,
      correctedByStaffId: this.correctedByStaffId,
      createdBy: this.createdBy,
      createdAt: this.createdAt,
      updatedAt: this.updatedAt,
      ...changes,
    })
  }
}

export interface OccurrenceAttendanceSummary {
  present: number
  absent: number
  excusedAbsent: number
  late: number
  total: number
}

export function buildOccurrenceAttendanceSummary(records: AttendanceRecord[], expectedTotal: number): OccurrenceAttendanceSummary {
  const summary: OccurrenceAttendanceSummary = {
    present: 0,
    absent: 0,
    excusedAbsent: 0,
    late: 0,
    total: expectedTotal,
  }

  for (const record of records) {
    if (record.status === AttendanceStatus.Present)
      summary.present += 1
    if (record.status === AttendanceStatus.Absent)
      summary.absent += 1
    if (
      record.status === AttendanceStatus.Absent
      && record.justificationStatus === AttendanceJustificationStatus.Excused
    ) {
      summary.excusedAbsent += 1
    }
    if (record.status === AttendanceStatus.Late)
      summary.late += 1
  }

  return summary
}
