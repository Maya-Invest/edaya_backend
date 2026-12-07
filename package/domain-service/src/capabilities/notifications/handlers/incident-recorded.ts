import type { Guardian, Incident, StudentIncidentInvolvement } from '@edaya/core'
import type { WorkflowNotificationContext } from '../delivery/workflow-notification-runner'
import { MessageDeliveryRecipientKind } from '@edaya/core'
import { loadInBatches } from '../../shared/bounded-reads'
import { accessRepositoriesOf, repositoriesOf } from '../../shared/repositories'
import { deliverNotification } from '../delivery/deliver-notification'
import { uniqueNotificationRecipients } from '../delivery/recipient-utils'
import {
  formatNotificationDate,
  formatPersonName,
  labelIncidentKind,
} from '../templates/format-notification-variables'
import { renderNotificationEnqueueContent } from '../templates/render-enqueue-content'
import { resolveSchoolContext } from '../templates/resolve-school-context'

export const INCIDENT_RECORDED_EVENT_KEY = 'incident.recorded'

export interface IncidentRecordedPayload {
  incident: Incident
  involvement: StudentIncidentInvolvement
}

export async function handleIncidentRecorded(
  context: WorkflowNotificationContext,
  payload: IncidentRecordedPayload,
): Promise<void> {
  const contextRepositories = accessRepositoriesOf(context, ['accountNotificationLocales'])
  const { incident, involvement } = payload
  if (incident.schoolId !== context.actor.schoolId) {
    return
  }

  const recipients = await resolveInvolvedGuardianRecipients(
    context,
    involvement.studentId,
    incident.schoolId,
  )
  if (recipients.length === 0) {
    return
  }

  const { schoolName, timeZone } = await resolveSchoolContext(contextRepositories, incident.schoolId)
  const student = await contextRepositories.students.findById(involvement.studentId)

  const content = await renderNotificationEnqueueContent(context.templateService, {
    schoolId: incident.schoolId,
    templateKey: INCIDENT_RECORDED_EVENT_KEY,
    variables: locale => ({
      schoolName,
      studentName: student
        ? formatPersonName(student.firstName, student.lastName)
        : involvement.studentId,
      incidentTitle: incident.title,
      incidentDescription: incident.description,
      incidentDate: formatNotificationDate(incident.date, timeZone, locale),
      incidentKindLabel: labelIncidentKind(incident.kind, locale),
    }),
  })

  await deliverNotification({
    notificationGateway: context.notificationGateway,
    repositories: contextRepositories,
  }, {
    schoolId: incident.schoolId,
    kind: 'event',
    eventKey: INCIDENT_RECORDED_EVENT_KEY,
    idempotencyKeyPrefix: `${INCIDENT_RECORDED_EVENT_KEY}:${incident.id}:${involvement.studentId}`,
    ...content,
    recipients: uniqueNotificationRecipients(recipients),
    metadata: {
      incidentId: incident.id,
      studentId: involvement.studentId,
      involvementRole: involvement.role,
      incidentKind: incident.kind,
    },
  })
}

async function resolveInvolvedGuardianRecipients(
  context: WorkflowNotificationContext,
  studentId: string,
  schoolId: string,
) {
  const repositories = repositoriesOf(context, ['guardianLinks', 'guardians'])
  const links = await repositories.guardianLinks.list({ studentId })
  const guardians = new Map((await loadInBatches([...new Set(links.map(link => link.guardianId))], ids => repositories.guardians.findByIds(ids))).map(guardian => [guardian.id, guardian]))
  const recipients: Array<{ kind: MessageDeliveryRecipientKind, id: string }> = []

  for (const link of links) {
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
