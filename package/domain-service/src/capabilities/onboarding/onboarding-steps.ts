import type { ActorMetadata } from '@edaya/authorization'
import type { ApplyStructureTemplateInput } from './apply-structure-template'
import type { InviteStaffMembersInput, InviteStaffMembersOptions } from './invite-staff-members'
import type { OnboardingSchoolApplication } from './onboarding-application'
import { requireActorSchoolId } from '@edaya/authorization'
import { repositoriesOf } from '../shared/repositories'
import { applyStructureTemplate } from './apply-structure-template'
import { inviteStaffMembers } from './invite-staff-members'
import { recordOnboardingAccountProgress } from './onboarding-account-state'

function runOnboardingStep<T>(application: OnboardingSchoolApplication, actor: ActorMetadata, operation: () => Promise<T>) {
  const repositories = repositoriesOf(application, ['advanceOnboardingProgress'])
  const { atomicExecution } = application.forActor(actor).baseService
  return atomicExecution.execute(async () => {
    const result = await operation()
    await recordOnboardingAccountProgress(repositories, actor, { maxReachedStep: 3 })
    return result
  }, { lockKeys: [`onboarding-step:${requireActorSchoolId(actor)}`] })
}

export function applyOnboardingStructure(application: OnboardingSchoolApplication, actor: ActorMetadata, input: ApplyStructureTemplateInput) {
  return runOnboardingStep(application, actor, () => applyStructureTemplate(application, actor, input))
}

export function inviteOnboardingStaff(application: OnboardingSchoolApplication, actor: ActorMetadata, input: InviteStaffMembersInput, options: InviteStaffMembersOptions) {
  return runOnboardingStep(application, actor, () => inviteStaffMembers(application, actor, input, options))
}
