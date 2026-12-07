import type { AccountInvitationKind, Guardian, StaffMember } from '@edaya/core'
import type { BaseSchoolService } from '../../services/base-school-service'
import { AccountInvitationContactChannel } from '@edaya/core'
import { AuthorizationError } from './access'

import { AccountInvitationServiceWorkflow } from './account-invitation-workflow'
import { normalizeInvitationEmail } from './resolve-invitation-contact'

export interface ScheduleAccountInvitationInput {
  kind: AccountInvitationKind
  targetId: string
  sendAccountInvitation?: boolean
  inviteEmail: string | undefined
}

export async function scheduleAccountInvitationIfEligible(
  baseService: BaseSchoolService,
  input: ScheduleAccountInvitationInput,
  entity: StaffMember | Guardian,
): Promise<void> {
  if (input.sendAccountInvitation === false) {
    return
  }
  const policy = await baseService.operationalPolicy()
  if (!policy.accountInvitationsEnabled || (input.sendAccountInvitation !== true && !policy.automaticInvitations)) {
    return
  }
  if (entity.subjectId) {
    return
  }

  const contactValue = normalizeInvitationEmail(input.inviteEmail)
  if (!contactValue)
    return
  try {
    await baseService.access.staffPermissions.assertAssign()
  }
  catch (error) {
    // A caller without invitation authority may still register an entity.
    // Once admitted, persistence failures must roll back the registration too.
    if (error instanceof AuthorizationError)
      return
    throw error
  }
  const workflow = new AccountInvitationServiceWorkflow(baseService)
  await workflow.sendAccountInvitation({
    kind: input.kind,
    targetId: input.targetId,
    contactChannel: AccountInvitationContactChannel.Email,
    contactValue,
  })
}
