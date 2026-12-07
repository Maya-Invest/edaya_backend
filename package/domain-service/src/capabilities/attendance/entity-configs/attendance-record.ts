import type { AttendanceRecord } from '@edaya/core'
import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { EntityConfigFactory } from '../../../services/entities/entity-config'
import { AttendanceJustificationStatus, AttendanceStatus, BusinessRuleViolationError } from '@edaya/core'

import { config } from '../../../services/entities/entity-config'
import { dateTime } from '../../../services/entities/entity-config/helper-utils'
import { directSchoolTenant } from '../../../services/entities/entity-config/tenant'
import { loadParticipation, subjectRoster } from '../../subject-enrollment/participation'

// Extracted from domain/scheduling/attendance-record.ts (PR3)
export const attendanceRecordConfig: EntityConfigFactory<AttendanceRecord> = ({ repositories, atomicExecution }) =>
  config({
    repository: repositories.attendance,
    tenant: directSchoolTenant(),
    resource: 'attendance',
    writeLockGroup: 'academic-state',

    gates: {
      preSave: validateAttendanceSave,
      preDelete: rejectAttendanceDelete,
    },
    atomicExecution,
  })

/** Marks change through attendance commands and corrections; they are never deleted. */
async function rejectAttendanceDelete(): Promise<void> {
  throw new BusinessRuleViolationError('ATTENDANCE_RECORD_DELETE_UNSUPPORTED', 'Attendance marks are corrected, not deleted')
}

async function validateAttendanceSave(
  entity: AttendanceRecord,
  existing: AttendanceRecord | undefined,
  repositories: Pick<SchoolRepositories, 'attendanceSheets' | 'enrollments' | 'lessonSessions' | 'subjectEnrollments'>,
): Promise<void> {
  if (existing && (entity.studentId !== existing.studentId || entity.sheetId !== existing.sheetId))
    throw new BusinessRuleViolationError('ATTENDANCE_RECORD_IMMUTABLE_TARGET', 'An attendance mark cannot move to another student or call')
  if (!existing) {
    const sheet = await repositories.attendanceSheets.findById(entity.sheetId)
    if (!sheet || sheet.schoolId !== entity.schoolId)
      throw new BusinessRuleViolationError('ATTENDANCE_SHEET_UNKNOWN', 'The attendance call does not exist in this school')
    let roster: string[] | undefined
    if (sheet.lessonSessionId) {
      const lesson = await repositories.lessonSessions.findById(sheet.lessonSessionId)
      if (lesson?.classSubjectId)
        roster = subjectRoster(await loadParticipation(repositories, [lesson.classGroupId]), lesson.classSubjectId, lesson.startsAt)
    }
    if (roster && !roster.includes(entity.studentId))
      throw new BusinessRuleViolationError('SUBJECT_PARTICIPATION_REQUIRED', 'Student does not participate in this subject at the occurrence date')
  }
  if (!existing)
    return

  const existingReviewed = isReviewedJustification(existing.justificationStatus)
  const proposedReviewed = isReviewedJustification(entity.justificationStatus)
  const isCorrection = entity.status !== existing.status
  if (isCorrection && existingReviewed) {
    throw new BusinessRuleViolationError('CORRECT_REVIEWED_ATTENDANCE_BLOCKED', 'Reviewed attendance must not be corrected without a reopen workflow')
  }
  if (!proposedReviewed)
    return

  if (existingReviewed && attendanceJustificationChanged(entity, existing)) {
    throw new BusinessRuleViolationError('JUSTIFICATION_ALREADY_REVIEWED', 'Attendance justification has already been reviewed')
  }
  if (existing.status !== AttendanceStatus.Absent || entity.status !== AttendanceStatus.Absent) {
    throw new BusinessRuleViolationError('JUSTIFICATION_ABSENCE_REQUIRED', 'Only an absent attendance record may receive a justification decision')
  }
  if (!entity.reason || entity.reason.trim().length === 0) {
    throw new BusinessRuleViolationError('JUSTIFICATION_REASON_REQUIRED', 'reason is required for an attendance justification decision')
  }
}

function isReviewedJustification(status: AttendanceJustificationStatus): boolean {
  return status === AttendanceJustificationStatus.Excused
    || status === AttendanceJustificationStatus.Rejected
}

function attendanceJustificationChanged(entity: AttendanceRecord, existing: AttendanceRecord): boolean {
  return entity.justificationStatus !== existing.justificationStatus
    || entity.reason !== existing.reason
    || entity.notes !== existing.notes
    || dateTime(entity.justifiedAt) !== dateTime(existing.justifiedAt)
    || entity.justifiedByStaffId !== existing.justifiedByStaffId
}
