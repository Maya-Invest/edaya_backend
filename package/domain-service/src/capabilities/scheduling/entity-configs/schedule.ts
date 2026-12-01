import type { Schedule } from '@edaya/core'
import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { EntityConfigFactory } from '../../../services/entities/entity-config'
import { ScheduleKind } from '@edaya/core'
import { config } from '../../../services/entities/entity-config'
import { classGroupLinkedTenant } from '../../../services/entities/entity-config/tenant'
import { denyResourceAccess } from '../access'

// Extracted from domain/scheduling/schedule.ts (PR3)
export const scheduleConfig: EntityConfigFactory<Schedule> = ({ repositories, atomicExecution }) =>
  config({
    repository: repositories.schedules,
    tenant: classGroupLinkedTenant('classGroupId'),
    resource: 'schedules',

    gates: {
      preSave: validateScheduleSave,
    },
    atomicExecution,
  })

export async function validateScheduleSave(
  schedule: Schedule,
  _existing: Schedule | undefined,
  repositories: Pick<SchoolRepositories, 'classGroups' | 'classSubjects'>,
): Promise<void> {
  const classGroup = await repositories.classGroups.findById(schedule.classGroupId)
  if (!classGroup || classGroup.schoolId !== schedule.schoolId) {
    denyResourceAccess()
  }
  if (schedule.scheduleKind === ScheduleKind.Lesson) {
    await requireValidClassSubject(schedule.classSubjectId, schedule.classGroupId, repositories)
  }
}

async function requireValidClassSubject(
  classSubjectId: string | undefined,
  classGroupId: string,
  repositories: Pick<SchoolRepositories, 'classSubjects'>,
): Promise<void> {
  if (!classSubjectId) {
    return
  }
  const classSubject = await repositories.classSubjects.findById(classSubjectId)
  if (!classSubject || classSubject.classGroupId !== classGroupId) {
    denyResourceAccess()
  }
}
