import type { ResolveInvitationDispatchRecipient } from '@edaya/core'
import type { BaseSchoolService } from '../../services/base-school-service'
import { denyResourceAccess } from '@edaya/authorization'
import { AccountInvitationContactChannel, AccountInvitationStatus } from '@edaya/core'
import { repositoriesOf } from '../shared/repositories'

/** Read current credential lifecycle through school/action scope before a queued invitation is sent. */
export async function resolveInvitationDispatchRecipient(
  base: BaseSchoolService,
  request: Parameters<ResolveInvitationDispatchRecipient>[0],
): ReturnType<ResolveInvitationDispatchRecipient> {
  const repositories = repositoriesOf(base, ['accountInvitations'])
  if (request.schoolId !== base.actor.schoolId)
    denyResourceAccess()
  const scope = await base.access.invitations.dispatchScope()
  const invitation = await repositories.accountInvitations.forAccess(scope).findById(request.invitationId)
  if (!invitation || invitation.kind === 'student' || invitation.status !== AccountInvitationStatus.Pending || invitation.expiresAt.getTime() <= Date.now()) {
    return undefined
  }
  if (
    invitation.contactChannel !== AccountInvitationContactChannel.Email
    && invitation.contactChannel !== AccountInvitationContactChannel.Phone
  ) {
    return undefined
  }
  let methodUnavailable = false
  if (invitation.contactChannel === AccountInvitationContactChannel.Phone) {
    const catalog = await base.templateService.resolveTemplateDocument(invitation.schoolId)
    const allowed = catalog.phonePolicy?.invitation.allowed ?? (catalog.invitationSmsEnabled ? ['sms'] : [])
    methodUnavailable = !allowed.includes(invitation.phoneMethod ?? 'sms')
  }
  return {
    schoolId: invitation.schoolId,
    invitationId: invitation.id,
    contactChannel: invitation.contactChannel,
    contactValue: invitation.contactValue,
    ...(methodUnavailable && { methodUnavailable }),
  }
}
