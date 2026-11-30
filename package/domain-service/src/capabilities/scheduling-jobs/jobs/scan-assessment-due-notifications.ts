import type { Assessment } from '@edaya/core'
import type { CronJobResult, SchoolCronJobContext } from '../cron-job-context'
import { AssessmentKind, MessageDeliveryRecipientKind, StudentClassEnrollmentStatus } from '@edaya/core'
import { enqueueTemplatedNotification } from '../../notifications/templates/enqueue-templated-notification'
import { resolveSchoolName } from '../../notifications/templates/resolve-school-name'
import {
  ASSESSMENT_DUE_SOON_EVENT_KEY,
  assessmentDueSoonDeliverAfter,
  assessmentDueSoonIdempotencyKey,
} from '../../notifications/triggers/assessment-due-soon'
import { loadInBatches } from '../../shared/bounded-reads'
import { repositoriesOf } from '../../shared/repositories'
import { isInJobNotificationWindow } from '../due-window'

export async function scanAssessmentDueNotifications(
  context: SchoolCronJobContext,
): Promise<CronJobResult> {
  const repositories = repositoriesOf(context.service.baseService, ['classGroups', 'enrollments', 'schools'])
  const assessments = await context.service.baseService.entities.assessments.list({})
  let processed = 0
  let skipped = 0
  const due = assessments.filter(assessment => shouldNotifyAssessmentDueSoon(assessment, context.asOf))
  const classGroups = new Map((await loadInBatches([...new Set(due.map(assessment => assessment.classGroupId))], ids => repositories.classGroups.findByIds(ids))).map(group => [group.id, group]))

  for (const assessment of assessments) {
    if (!shouldNotifyAssessmentDueSoon(assessment, context.asOf)) {
      skipped += 1
      continue
    }

    const classGroup = classGroups.get(assessment.classGroupId)
    if (!classGroup || classGroup.schoolId !== context.actor.schoolId) {
      skipped += 1
      continue
    }

    const enrollments = await repositories.enrollments.list({
      classGroupId: assessment.classGroupId,
      status: StudentClassEnrollmentStatus.Active,
    })
    if (enrollments.length === 0) {
      skipped += 1
      continue
    }

    const schoolName = await resolveSchoolName(
      repositories,
      classGroup.schoolId,
    )
    await enqueueTemplatedNotification(context.service.baseService, {
      idempotencyKey: assessmentDueSoonIdempotencyKey(assessment.id),
      schoolId: classGroup.schoolId,
      kind: 'job',
      eventKey: ASSESSMENT_DUE_SOON_EVENT_KEY,
      templateKey: ASSESSMENT_DUE_SOON_EVENT_KEY,
      variables: {
        schoolName,
        assessmentTitle: assessment.title,
        dueDate: assessment.dueAt!.toISOString().slice(0, 10),
      },
      recipients: enrollments.map(enrollment => ({
        kind: MessageDeliveryRecipientKind.Student,
        id: enrollment.studentId,
      })),
      deliverAfter: assessmentDueSoonDeliverAfter(assessment.dueAt!),
      metadata: {
        assessmentId: assessment.id,
        classGroupId: assessment.classGroupId,
      },
    })
    processed += 1
  }

  return { processed, skipped }
}

function shouldNotifyAssessmentDueSoon(assessment: Assessment, asOf: Date): boolean {
  if (assessment.kind !== AssessmentKind.Homework || !assessment.dueAt || assessment.completedAt) {
    return false
  }
  return isInJobNotificationWindow(
    assessmentDueSoonDeliverAfter(assessment.dueAt),
    assessment.dueAt,
    asOf,
  )
}
