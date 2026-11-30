import type { FamilyFeedbackTarget } from '@edaya/core'
import type { BaseSchoolService } from '../../services/base-school-service'
import { denyResourceAccess } from '@edaya/authorization'
import { repositoriesOf } from '../shared/repositories'

export function actorSubjectId(base: BaseSchoolService): string | undefined {
  const actor = base.actor
  if (actor.kind === 'staff' || actor.kind === 'guardian' || actor.kind === 'student' || actor.kind === 'teacher' || actor.kind === 's2s')
    return actor.subjectId
  return undefined
}

export function isFamilyFeedbackSystemActor(base: BaseSchoolService): boolean {
  return base.actor.kind === 'system' && base.actor.systemId === 'advanceFamilyFeedbackCampaigns'
}

export function isFamilyFeedbackSeedActor(base: BaseSchoolService): boolean {
  return base.actor.kind === 'system' && base.actor.systemId === 'fixture-seed'
}

export async function evaluatedTeacherSubjectId(base: BaseSchoolService, teacherId: string): Promise<string | undefined> {
  const repositories = repositoriesOf(base, ['teachers'])
  const teacher = await repositories.teachers.forSchool!(base.actor.schoolId).findById(teacherId)
  return teacher?.subjectId
}

export async function isEvaluatedSubject(base: BaseSchoolService, teacherId: string): Promise<boolean> {
  const evaluatedSubjectId = await evaluatedTeacherSubjectId(base, teacherId)
  const subjectId = actorSubjectId(base)
  return Boolean(evaluatedSubjectId && subjectId && evaluatedSubjectId === subjectId)
}

export async function assertNotEvaluatedSubject(base: BaseSchoolService, teacherId: string): Promise<void> {
  if (await isEvaluatedSubject(base, teacherId))
    denyResourceAccess()
}

export async function assertFamilyFeedbackManage(base: BaseSchoolService): Promise<void> {
  if (isFamilyFeedbackSystemActor(base) || isFamilyFeedbackSeedActor(base))
    return
  if (base.actor.kind !== 'staff' && base.actor.kind !== 's2s')
    denyResourceAccess()
  await base.access.familyFeedback.assertManage()
}

export async function assertFamilyFeedbackRead(base: BaseSchoolService): Promise<void> {
  if (isFamilyFeedbackSystemActor(base) || isFamilyFeedbackSeedActor(base))
    return
  if (base.actor.kind !== 'staff' && base.actor.kind !== 's2s')
    denyResourceAccess()
  await base.access.familyFeedback.assertRead()
}

export async function assertFamilyFeedbackPublish(base: BaseSchoolService): Promise<void> {
  if (base.actor.kind !== 'staff')
    denyResourceAccess()
  await base.access.familyFeedback.assertPublish()
}

export async function assertFamilyFeedbackModerateTarget(
  base: BaseSchoolService,
  target: Pick<FamilyFeedbackTarget, 'teacherId'>,
): Promise<void> {
  if (base.actor.kind !== 'staff')
    denyResourceAccess()
  await assertNotEvaluatedSubject(base, target.teacherId)
  await base.access.familyFeedback.assertModerate()
}

// The capability's only entry point to @edaya/authorization; a policy change touches this file, not every use case.
export { AuthorizationError, denyResourceAccess, resolveAuditActorId } from '@edaya/authorization'
