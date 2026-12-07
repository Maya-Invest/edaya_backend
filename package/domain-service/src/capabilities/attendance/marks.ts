import type { AttendanceStatus } from '@edaya/core'
import type { SchoolRepositories } from '../../ports/school-repositories'
import type { BaseSchoolService } from '../../services/base-school-service'
import { AttendanceJustificationStatus, AttendanceRecord } from '@edaya/core'
import { ATTENDANCE_RECORDED_EVENT_KEY, runWorkflowNotifications } from '../notifications'

/**
 * Applies a correction to an official mark, from an approved request or a staff correction.
 * Changing the status clears any justification, which belonged to the previous status.
 */
export async function correctAttendanceMark(
  base: BaseSchoolService,
  repositories: Pick<SchoolRepositories, 'attendance'>,
  record: AttendanceRecord,
  change: { status: AttendanceStatus, notes: string | null },
  correctedBy: string,
): Promise<AttendanceRecord> {
  const now = new Date()
  const changedStatus = record.status !== change.status
  const next = new AttendanceRecord({
    ...record.data,
    status: change.status,
    notes: change.notes ?? undefined,
    ...(changedStatus ? { justificationStatus: AttendanceJustificationStatus.None, reason: undefined, justifiedAt: undefined, justifiedByStaffId: undefined } : {}),
    correctedAt: now,
    correctedByStaffId: correctedBy,
    updatedAt: now,
  })
  await repositories.attendance.save(next)
  await runWorkflowNotifications(base, ATTENDANCE_RECORDED_EVENT_KEY, { records: [next], schoolId: record.schoolId, correction: true })
  return next
}
