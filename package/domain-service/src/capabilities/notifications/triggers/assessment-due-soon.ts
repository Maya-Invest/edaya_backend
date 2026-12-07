import type { Assessment } from '@edaya/core'
import type { DeliverNotificationDeps } from '../delivery/deliver-notification'
import type { NotificationTriggerRegistration } from '../notification-trigger-registry'
import { ASSESSMENT_DUE_SOON_EVENT_KEY, ASSESSMENT_DUE_SOON_LEAD_DAYS, AssessmentKind, MessageDeliveryRecipientKind } from '@edaya/core'
import { assessmentDate } from '../../academics/marks-state'
import { accessRepositoriesOf } from '../../shared/repositories'
import { loadParticipation, subjectRoster } from '../../subject-enrollment/participation'
import { cancelNotificationDeliveries } from '../delivery/deliver-notification'
import { formatNotificationDueLabel } from '../templates/format-notification-variables'
import { renderNotificationEnqueueContent } from '../templates/render-enqueue-content'
import {
  resolveClassGroupName,
  resolveSubjectNameFromClassSubject,
} from '../templates/resolve-notification-labels'
import { resolveSchoolContext } from '../templates/resolve-school-context'

export { ASSESSMENT_DUE_SOON_EVENT_KEY, ASSESSMENT_DUE_SOON_LEAD_DAYS } from '@edaya/core'

export function assessmentDueSoonIdempotencyKey(assessmentId: string): string {
  return `${ASSESSMENT_DUE_SOON_EVENT_KEY}:${assessmentId}`
}

export function assessmentDueSoonDeliverAfter(dueAt: Date): Date {
  const deliverAfter = new Date(dueAt)
  deliverAfter.setUTCDate(deliverAfter.getUTCDate() - ASSESSMENT_DUE_SOON_LEAD_DAYS)
  return deliverAfter
}

export function assessmentDueSoonPredicate(
  entity: Assessment,
  existing: Assessment | undefined,
): boolean {
  const wasHomeworkDue = existing?.kind === AssessmentKind.Homework && Boolean(existing.dueAt)
  const isHomeworkDue = entity.kind === AssessmentKind.Homework && Boolean(entity.dueAt)

  if (!wasHomeworkDue && !isHomeworkDue) {
    return false
  }

  if (entity.completedAt && !existing?.completedAt) {
    return true
  }
  if (!entity.dueAt && existing?.dueAt) {
    return true
  }
  if (entity.dueAt && entity.dueAt.getTime() !== existing?.dueAt?.getTime()) {
    return true
  }
  if (!existing && entity.dueAt) {
    return true
  }
  return false
}

export const assessmentDueSoonTrigger: NotificationTriggerRegistration<Assessment> = {
  entityKey: 'assessments',
  predicate: assessmentDueSoonPredicate,
  resolver: async (entity, existing, context) => {
    const contextRepositories = accessRepositoriesOf(context, ['accountNotificationLocales'])
    if (entity.kind !== AssessmentKind.Homework && existing?.kind !== AssessmentKind.Homework) {
      return null
    }
    const idempotencyKey = assessmentDueSoonIdempotencyKey(entity.id)
    const deps: DeliverNotificationDeps = {
      notificationGateway: context.notificationGateway,
      repositories: contextRepositories,
    }

    const classGroup = await contextRepositories.classGroups.findById(entity.classGroupId)
    if (!classGroup || classGroup.schoolId !== context.actor.schoolId) {
      return null
    }

    if (entity.kind !== AssessmentKind.Homework || entity.completedAt || !entity.dueAt) {
      await cancelNotificationDeliveries(deps, classGroup.schoolId, idempotencyKey)
      return null
    }

    const roster = subjectRoster(await loadParticipation(contextRepositories, [entity.classGroupId]), entity.classSubjectId, await assessmentDate(entity, contextRepositories))
    const recipients = roster.map(studentId => ({ kind: MessageDeliveryRecipientKind.Student, id: studentId }))

    if (existing?.dueAt?.getTime() === entity.dueAt.getTime()) {
      return null
    }

    if (recipients.length === 0) {
      return null
    }

    const { schoolName, timeZone } = await resolveSchoolContext(contextRepositories, classGroup.schoolId)
    const [classGroupName, subjectName] = await Promise.all([
      resolveClassGroupName(contextRepositories, entity.classGroupId),
      resolveSubjectNameFromClassSubject(contextRepositories, entity.classSubjectId),
    ])
    const dueAt = entity.dueAt
    const content = await renderNotificationEnqueueContent(context.templateService, {
      schoolId: classGroup.schoolId,
      templateKey: ASSESSMENT_DUE_SOON_EVENT_KEY,
      variables: locale => ({
        schoolName,
        assessmentTitle: entity.title,
        dueDate: formatNotificationDueLabel(dueAt, timeZone, locale),
        dueDateLabel: formatNotificationDueLabel(dueAt, timeZone, locale),
        classGroupName,
        subjectName,
      }),
    })

    return {
      idempotencyKey,
      schoolId: classGroup.schoolId,
      kind: 'job',
      eventKey: ASSESSMENT_DUE_SOON_EVENT_KEY,
      ...content,
      recipients,
      deliverAfter: assessmentDueSoonDeliverAfter(entity.dueAt),
      metadata: {
        assessmentId: entity.id,
        classGroupId: entity.classGroupId,
      },
    }
  },
}
