import type { AttendanceRecord, Guardian } from '@edaya/core'
import type { DeliverNotificationDeps } from '../delivery/deliver-notification'
import type { WorkflowNotificationContext } from '../delivery/workflow-notification-runner'
import { AttendanceStatus, MessageDeliveryRecipientKind } from '@edaya/core'
import { loadInBatches } from '../../shared/bounded-reads'
import { accessRepositoriesOf, repositoriesOf } from '../../shared/repositories'
import { deliverNotification } from '../delivery/deliver-notification'
import { uniqueNotificationRecipients } from '../delivery/recipient-utils'
import {
  formatNotificationDate,
  formatNotificationTime,
  formatNotificationTimeRange,
  formatPersonName,
  labelAttendanceStatus,
} from '../templates/format-notification-variables'
import { renderNotificationEnqueueContent } from '../templates/render-enqueue-content'
import { resolveClassGroupName } from '../templates/resolve-notification-labels'
import { resolveSchoolContext } from '../templates/resolve-school-context'

export const ATTENDANCE_RECORDED_EVENT_KEY = 'attendance.recorded'

const NOTIFY_STATUSES = new Set<AttendanceStatus>([
  AttendanceStatus.Absent,
  AttendanceStatus.Late,
])

export interface AttendanceRecordedPayload {
  records: AttendanceRecord[]
  schoolId: string
  correction?: boolean
}

export async function handleAttendanceRecorded(
  context: WorkflowNotificationContext,
  payload: AttendanceRecordedPayload,
): Promise<void> {
  const contextRepositories = accessRepositoriesOf(context, ['accountNotificationLocales'])
  if (payload.schoolId !== context.actor.schoolId) {
    return
  }

  const { schoolName, timeZone } = await resolveSchoolContext(contextRepositories, payload.schoolId)
  const deps: DeliverNotificationDeps = {
    notificationGateway: context.notificationGateway,
    repositories: contextRepositories,
  }

  const notified = payload.records.filter(record => payload.correction || NOTIFY_STATUSES.has(record.status))
  const students = new Map((await loadInBatches([...new Set(notified.map(record => record.studentId))], ids => contextRepositories.students.findByIds(ids))).map(student => [student.id, student]))
  for (const record of payload.records) {
    if (!payload.correction && !NOTIFY_STATUSES.has(record.status)) {
      continue
    }

    const recipients = await resolveAttendanceGuardianRecipients(
      context,
      record.studentId,
      payload.schoolId,
    )
    if (recipients.length === 0) {
      continue
    }

    const student = students.get(record.studentId)
    const occurrence = await resolveAttendanceOccurrence(context, record)
    const classGroupName = await resolveClassGroupName(
      contextRepositories,
      occurrence?.classGroupId,
    )

    const content = await renderNotificationEnqueueContent(context.templateService, {
      schoolId: payload.schoolId,
      templateKey: ATTENDANCE_RECORDED_EVENT_KEY,
      variables: locale => ({
        schoolName,
        studentName: student
          ? formatPersonName(student.firstName, student.lastName)
          : record.studentId,
        status: record.status,
        statusLabel: labelAttendanceStatus(record.status, locale),
        sessionTitle: occurrence ? occurrence.title ?? dailyAttendanceTitle(locale) : record.sheetId,
        sessionDate: occurrence ? formatNotificationDate(occurrence.startsAt, timeZone, locale) : '',
        sessionTime: occurrence
          ? formatNotificationTime(occurrence.startsAt, timeZone, locale)
          : '',
        sessionTimeRange: occurrence
          ? formatNotificationTimeRange(occurrence.startsAt, occurrence.endsAt, timeZone, locale)
          : '',
        classGroupName,
      }),
    })

    const idempotencyKeyPrefix = `${ATTENDANCE_RECORDED_EVENT_KEY}:${record.studentId}:${record.sheetId}:${record.status}${payload.correction ? `:${record.updatedAt.toISOString()}` : ''}`
    await deliverNotification(deps, {
      schoolId: payload.schoolId,
      kind: 'event',
      eventKey: ATTENDANCE_RECORDED_EVENT_KEY,
      idempotencyKeyPrefix,
      ...content,
      recipients: uniqueNotificationRecipients(recipients),
      metadata: {
        studentId: record.studentId,
        anchorKey: record.sheetId,
        status: record.status,
      },
    })
  }
}

/** The occurrence a mark belongs to: its lesson, or the calendar day of a class daily call. */
async function resolveAttendanceOccurrence(
  context: WorkflowNotificationContext,
  record: AttendanceRecord,
): Promise<{ classGroupId?: string, title?: string, startsAt: Date, endsAt: Date } | undefined> {
  const repositories = repositoriesOf(context, ['attendanceSheets', 'lessonSessions'])
  const sheet = await repositories.attendanceSheets.findById(record.sheetId)
  if (!sheet)
    return undefined
  if (!sheet.lessonSessionId)
    return { classGroupId: sheet.classGroupId, startsAt: sheet.date, endsAt: new Date(sheet.date.getTime() + 86_400_000) }
  const lessonSession = await repositories.lessonSessions.findById(sheet.lessonSessionId)
  if (!lessonSession)
    return undefined
  return {
    classGroupId: lessonSession.classGroupId,
    title: lessonSession.displayLabel,
    startsAt: lessonSession.startsAt,
    endsAt: lessonSession.endsAt,
  }
}

function dailyAttendanceTitle(locale: string): string {
  return locale.startsWith('fr') ? 'Appel du jour' : 'Daily attendance'
}

async function resolveAttendanceGuardianRecipients(
  context: WorkflowNotificationContext,
  studentId: string,
  schoolId: string,
) {
  const repositories = repositoriesOf(context, ['guardianLinks', 'guardians'])
  const links = await repositories.guardianLinks.list({ studentId })
  const guardians = new Map((await loadInBatches([...new Set(links.map(link => link.guardianId))], ids => repositories.guardians.findByIds(ids))).map(guardian => [guardian.id, guardian]))
  const recipients: Array<{ kind: MessageDeliveryRecipientKind, id: string }> = []

  for (const link of links) {
    if (!link.receivesAttendanceAlerts) {
      continue
    }
    const guardian = guardians.get(link.guardianId)
    if (!guardian || guardian.schoolId !== schoolId || !guardianAllowsNotifications(guardian)) {
      continue
    }
    recipients.push({
      kind: MessageDeliveryRecipientKind.Guardian,
      id: guardian.id,
    })
  }

  return recipients
}

function guardianAllowsNotifications(guardian: Guardian): boolean {
  return guardian.hasAccess
}
