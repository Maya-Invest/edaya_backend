import type { AttendanceSheet } from '@edaya/core'
import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { EntityConfigFactory } from '../../../services/entities/entity-config'
import { AttendanceSheetKind, BusinessRuleViolationError } from '@edaya/core'
import { config } from '../../../services/entities/entity-config'
import { directSchoolTenant } from '../../../services/entities/entity-config/tenant'

export const attendanceSheetConfig: EntityConfigFactory<AttendanceSheet> = ({ repositories, atomicExecution }) =>
  config({
    repository: repositories.attendanceSheets,
    tenant: directSchoolTenant(),
    resource: 'attendanceSheets',
    writeLockGroup: 'academic-state',
    gates: {
      preSave: validateAttendanceSheetSave,
      preDelete: validateAttendanceSheetDelete,
    },
    atomicExecution,
  })

/** A sheet stays attached to the occurrence it was created for. */
async function validateAttendanceSheetSave(sheet: AttendanceSheet, existing: AttendanceSheet | undefined, repositories: Pick<SchoolRepositories, 'classGroups' | 'lessonSessions'>): Promise<void> {
  if (existing && (existing.kind !== sheet.kind || existing.classGroupId !== sheet.classGroupId || existing.lessonSessionId !== sheet.lessonSessionId))
    throw new BusinessRuleViolationError('ATTENDANCE_SHEET_OCCURRENCE_IMMUTABLE', 'An attendance sheet cannot move to another occurrence')
  if (existing?.submitted && !sheet.submitted)
    throw new BusinessRuleViolationError('ATTENDANCE_SHEET_SUBMITTED', 'A submitted attendance call cannot return to draft')
  const classGroup = await repositories.classGroups.findById(sheet.classGroupId)
  if (!classGroup || classGroup.schoolId !== sheet.schoolId)
    throw new BusinessRuleViolationError('ATTENDANCE_SHEET_CLASS_UNKNOWN', 'The attendance class group does not belong to this school')
  if (sheet.kind === AttendanceSheetKind.Lesson) {
    const lesson = await repositories.lessonSessions.findById(sheet.lessonSessionId!)
    if (!lesson || lesson.schoolId !== sheet.schoolId || lesson.classGroupId !== sheet.classGroupId)
      throw new BusinessRuleViolationError('ATTENDANCE_SHEET_LESSON_UNKNOWN', 'The attendance lesson does not belong to this class group')
  }
}

async function validateAttendanceSheetDelete(sheet: AttendanceSheet, repositories: Pick<SchoolRepositories, 'attendance'>): Promise<void> {
  if (sheet.submitted || await repositories.attendance.findOne({ sheetId: sheet.id }))
    throw new BusinessRuleViolationError('ATTENDANCE_SHEET_IN_USE', 'A submitted attendance call or one with marks cannot be deleted')
}
