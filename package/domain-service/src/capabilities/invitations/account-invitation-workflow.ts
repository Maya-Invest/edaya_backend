import type { AccountInvitationRepository, Guardian, StaffMember, Teacher } from '@edaya/core'
import type { LinkSubjectToActorResult } from '../account-linking/link-subject-to-actor'
import type { BaseSchoolService } from '../base-school-service'
import type { InvitationWorkflowRepositories } from '../runtime/workflow-repository-catalog'
import { randomUUID } from 'node:crypto'
import { denyResourceAccess } from '@edaya/authorization'
import { AccountInvitation, AccountInvitationContactChannel, AccountInvitationKind, AccountInvitationStatus, BusinessRuleViolationError, School as SchoolEntity, withShortName } from '@edaya/core'
import { ACCOUNT_INVITATION_TTL_MS } from '../../capabilities/invitations/constants'
import { invitationLifecycleLockKey } from '../../capabilities/invitations/invitation-lifecycle'
import { normalizeInvitationEmail, normalizeInvitationPhone, resolveInviteeDisplayName } from '../../capabilities/invitations/resolve-invitation-contact'
import { renderInvitationContent } from '../../capabilities/notifications/templates/render-enqueue-content'
import { resolveSchoolName } from '../../capabilities/notifications/templates/resolve-school-name'
import { linkSubjectToActor } from '../account-linking/link-subject-to-actor'

import { pickWorkflowRepositories } from '../runtime/workflow-repository-catalog'
import { BaseServiceWorkflow } from './base-service-workflow'

export interface SendAccountInvitationInput {
  kind: AccountInvitationKind
  targetId: string
  /** @deprecated Ignored: invitations use the school's default notification language. */
  locale?: 'fr' | 'en'
  phoneMethod?: 'sms' | 'whatsapp'
  contactChannel?: AccountInvitationContactChannel
  contactValue: string

}

export interface SendAccountInvitationResult {
  invitation: AccountInvitation
}

export interface ResendAccountInvitationInput extends Partial<Pick<SendAccountInvitationInput, 'contactChannel' | 'contactValue' | 'phoneMethod' | 'locale'>> {
  invitationId: string

}

export interface RevokeAccountInvitationInput {
  invitationId: string
}

export interface AcceptAccountInvitationByIdInput {
  invitationId: string
  subjectId: string
  contactValue?: string
}

export type AcceptAccountInvitationResult = Exclude<LinkSubjectToActorResult, { kind: 'student' }>
type ActiveInvitation = AccountInvitation & { readonly kind: AccountInvitationKind }

function assertSupportedInvitation(invitation: AccountInvitation): asserts invitation is ActiveInvitation {
  if (invitation.kind === 'student')
    throw new BusinessRuleViolationError('INVITATION_KIND_RETIRED', 'Student invitations are retired')
}

export class AccountInvitationServiceWorkflow extends BaseServiceWorkflow {
  private readonly repositories: InvitationWorkflowRepositories

  constructor(base: BaseSchoolService) {
    super(base)
    this.repositories = pickWorkflowRepositories('invitations', base.repositories)
  }

  async sendAccountInvitation(input: SendAccountInvitationInput): Promise<SendAccountInvitationResult> {
    return this.baseService.atomicExecution.execute(async () => {
      await this.baseService.access.staffPermissions.assertAssign()
      return this.createAndDeliverInvitation(input)
    }, { lockKeys: [this.invitationLockKey(input.kind, input.targetId)] })
  }

  async resendAccountInvitation(input: ResendAccountInvitationInput): Promise<SendAccountInvitationResult> {
    const existing = await this.requireInvitationInSchool(input.invitationId)
    return this.baseService.atomicExecution.execute(async () => {
      await this.baseService.access.staffPermissions.assertAssign()
      const current = await this.requireInvitationInSchool(input.invitationId)
      assertSupportedInvitation(current)
      if (current.status === AccountInvitationStatus.Accepted) {
        throw new BusinessRuleViolationError(
          'INVITATION_ALREADY_ACCEPTED',
          'This invitation has already been accepted',
        )
      }
      if (current.status !== AccountInvitationStatus.Pending) {
        // A legacy or expired invitation is still reissuable until a newer one exists.
        const stale = current.status === AccountInvitationStatus.Revoked
          || await this.repositories.accountInvitations.findOne({
            schoolId: current.schoolId,
            kind: current.kind,
            targetId: current.targetId,
            id: { $ne: current.id },
            $or: [{ status: AccountInvitationStatus.Pending }, { createdAt: { $gte: current.createdAt } }],
          })
        if (stale)
          throw new BusinessRuleViolationError('INVITATION_STALE_TRANSITION', 'Refresh the latest invitation before reissuing it')
      }
      const channel = input.contactChannel ?? current.contactChannel
      if (channel !== current.contactChannel && !input.contactValue)
        throw new BusinessRuleViolationError('INVITATION_CONTACT_REQUIRED', 'Select a destination for the new channel')
      const replacement = await this.createAndDeliverInvitation({
        kind: current.kind,
        targetId: current.targetId,
        locale: input.locale,
        contactChannel: channel,
        phoneMethod: input.phoneMethod ?? (input.contactChannel === AccountInvitationContactChannel.Email ? undefined : current.phoneMethod),
        contactValue: input.contactValue ?? current.contactValue,
      })
      if (current.status === AccountInvitationStatus.ReissueRequired)
        await this.transitionInvitation(current, current.copyWith({ status: AccountInvitationStatus.Revoked }))
      return replacement
    }, { lockKeys: [this.invitationLockKey(existing.kind, existing.targetId)] })
  }

  async revokeAccountInvitation(input: RevokeAccountInvitationInput): Promise<AccountInvitation> {
    const existing = await this.requireInvitationInSchool(input.invitationId)
    return this.baseService.atomicExecution.execute(async () => {
      await this.baseService.access.staffPermissions.assertAssign()
      const current = await this.requireInvitationInSchool(input.invitationId)
      if (current.status === AccountInvitationStatus.Accepted) {
        throw new BusinessRuleViolationError(
          'INVITATION_ALREADY_ACCEPTED',
          'Accepted invitations cannot be revoked',
        )
      }
      if (current.status === AccountInvitationStatus.Revoked) {
        return current
      }
      await this.revokeInvitationDelivery(current)
      const revoked = current.copyWith({ status: AccountInvitationStatus.Revoked })
      await this.transitionInvitation(current, revoked)
      return revoked
    }, { lockKeys: [this.invitationLockKey(existing.kind, existing.targetId)] })
  }

  async acceptAccountInvitationById(
    input: AcceptAccountInvitationByIdInput,
  ): Promise<AcceptAccountInvitationResult> {
    const preview = await this.repositories.accountInvitations.findById(input.invitationId)
    if (!preview) {
      throw new BusinessRuleViolationError('INVITATION_NOT_FOUND', 'Invitation not found or invalid')
    }
    return this.baseService.atomicExecution.execute(async () => {
      await this.baseService.access.invitations.assertAccept()
      const invitation = await this.requireValidInvitationId(input.invitationId)
      return this.completeAccept(invitation, input.subjectId, input.contactValue)
    }, { lockKeys: [invitationLifecycleLockKey(preview.schoolId, preview.kind, preview.targetId)] })
  }

  async redeemClaim(invitation: AccountInvitation, prepare: (current: AccountInvitation) => Promise<string | undefined>) {
    return this.baseService.atomicExecution.execute(async () => {
      await this.baseService.access.invitations.assertAccept()
      const current = await this.requireValidInvitationId(invitation.id)
      if (current.schoolId !== this.baseService.actor.schoolId || !current.tokenHash.startsWith('l1:'))
        throw new BusinessRuleViolationError('INVITATION_NOT_FOUND', 'Invalid invitation')
      if (current.status === AccountInvitationStatus.Pending) {
        const { entity } = await this.loadLinkedEntity(current)
        if (entity.schoolId !== current.schoolId || entity.subjectId)
          throw new BusinessRuleViolationError('INVITATION_TARGET_UNAVAILABLE', 'The invited profile is unavailable')
      }
      const subjectId = await prepare(current)
      if (!subjectId)
        return undefined
      await this.completeAccept(current, subjectId, current.contactValue)
      return subjectId
    }, { lockKeys: [invitationLifecycleLockKey(invitation.schoolId, invitation.kind, invitation.targetId)] })
  }

  private invitationLockKey(kind: AccountInvitation['kind'], targetId: string): string {
    return invitationLifecycleLockKey(this.baseService.actor.schoolId, kind, targetId)
  }

  private async saveInvitation(invitation: AccountInvitation): Promise<void> {
    const existing = await this.repositories.accountInvitations.forSchool!(this.baseService.actor.schoolId).findById(invitation.id)
    const scope = await this.baseService.access.invitations.assertSave(invitation, existing)
    await this.repositories.accountInvitations.forAccess(scope).save(invitation)
  }

  private async transitionInvitation(
    current: AccountInvitation,
    next: AccountInvitation,
  ): Promise<void> {
    const existing = await this.repositories.accountInvitations.forSchool!(this.baseService.actor.schoolId).findById(current.id)
    const scope = await this.baseService.access.invitations.assertSave(next, existing ?? current)
    const store = this.repositories.accountInvitations.forAccess(scope) as AccountInvitationRepository
    const updated = await store.compareAndSetStatus(current.id, current.status, next)
    if (!updated) {
      throw new BusinessRuleViolationError(
        'INVITATION_STALE_TRANSITION',
        'Invitation was changed by another request',
      )
    }
  }

  private async createAndDeliverInvitation(
    input: SendAccountInvitationInput,
  ): Promise<SendAccountInvitationResult> {
    if (!this.baseService.accountInvitationsEnabled)
      throw new BusinessRuleViolationError('method_unavailable', 'Invitations are disabled')
    const channel = input.contactChannel ?? AccountInvitationContactChannel.Email
    const target = await this.requireUnlinkedTarget(input.kind, input.targetId)
    const displayName = resolveInviteeDisplayName(target)
    const contactValue = channel === AccountInvitationContactChannel.Phone
      ? normalizeInvitationPhone(input.contactValue)
      : normalizeInvitationEmail(input.contactValue)
    if (!contactValue)
      throw new BusinessRuleViolationError('INVITATION_CONTACT_REQUIRED', 'Select a deliverable invitation contact')
    const signInEligible = this.baseService.authContactResolver?.canSignInWithContact
    if (signInEligible && !await signInEligible(channel, contactValue))
      throw new BusinessRuleViolationError('method_unavailable', 'Sign-in is unavailable for this contact')
    let phoneMethod: 'sms' | 'whatsapp' | undefined
    if (channel === AccountInvitationContactChannel.Phone) {
      const methods = await this.invitationPhoneOptions(contactValue)
      phoneMethod = input.phoneMethod ?? methods[0]
      if (!phoneMethod || !methods.includes(phoneMethod))
        throw new BusinessRuleViolationError('method_unavailable', 'Selected invitation delivery method is unavailable')
    }
    else if (this.baseService.invitationDelivery.emailEnabled === false || input.phoneMethod) {
      throw new BusinessRuleViolationError('method_unavailable', 'Select phone to use this delivery method')
    }

    const pending = await this.repositories.accountInvitations.findPendingByTarget(
      this.baseService.actor.schoolId,
      input.kind,
      input.targetId,
    )
    if (pending) {
      await this.revokeInvitationDelivery(pending)
      await this.transitionInvitation(pending, pending.copyWith({
        status: AccountInvitationStatus.Revoked,
      }))
    }

    const security = this.baseService.invitationSecurity
    let token = security.generate()
    while (await this.repositories.accountInvitations.findByTokenHash(security.digest(token)))
      token = security.generate()
    const tokenHash = security.digest(token)
    const now = new Date()
    const invitation = new AccountInvitation({
      id: randomUUID(),
      schoolId: this.baseService.actor.schoolId,
      kind: input.kind,
      targetId: input.targetId,
      contactChannel: channel,
      phoneMethod,
      contactValue,
      tokenHash,
      status: AccountInvitationStatus.Pending,
      expiresAt: new Date(now.getTime() + ACCOUNT_INVITATION_TTL_MS),
      createdByStaffId: this.requireStaffActorId(),
      createdAt: now,
      lastSentAt: now,
    })

    await this.saveInvitation(invitation)

    const schoolName = await resolveSchoolName(this.repositories, invitation.schoolId)
    // Invitations and resends use the school default language; the sender's language no longer applies.
    const { locale, emailSubject, emailBody, smsBody } = await renderInvitationContent(
      this.baseService.templateService,
      {
        schoolId: invitation.schoolId,
        variables: {
          schoolName,
          inviteeName: displayName,
          inviteUrl: '{{inviteUrl}}',
          expiresAt: invitation.expiresAt.toISOString(),
          actorKind: input.kind,
        },
      },
    )

    await this.baseService.invitationDelivery.deliver({
      invitationId: invitation.id,
      schoolId: invitation.schoolId,
      contactChannel: invitation.contactChannel,
      contactValue: invitation.contactValue,
      displayName,
      actorKind: input.kind,
      encryptedToken: security.seal(invitation.id, token),
      expiresAt: invitation.expiresAt,
      locale,
      emailSubject,
      emailBody,
      smsBody,
      schoolName,
      phoneMethod,
    })

    return { invitation }
  }

  async invitationPhoneOptions(destination?: string): Promise<('sms' | 'whatsapp')[]> {
    await this.baseService.access.staffPermissions.assertAssign()
    const catalog = await this.baseService.templateService.resolveTemplateDocument(this.baseService.actor.schoolId)
    const policy = catalog.phonePolicy?.invitation
    const allowed = policy?.allowed ?? (catalog.invitationSmsEnabled ? ['sms'] : [])
    const enabled = this.baseService.invitationDelivery.phoneMethods?.(destination) ?? []
    return [...enabled].filter(method => allowed.includes(method)).sort((a, b) => Number(b === policy?.default) - Number(a === policy?.default))
  }

  private requireUnlinkedTarget(kind: AccountInvitationKind, targetId: string) {
    switch (kind) {
      case AccountInvitationKind.Staff: return this.requireUnlinkedStaff(targetId)
      case AccountInvitationKind.Guardian: return this.requireUnlinkedGuardian(targetId)
      case AccountInvitationKind.Teacher: return this.requireUnlinkedTeacher(targetId)
      default: throw new BusinessRuleViolationError('INVITATION_KIND_UNSUPPORTED', 'Unsupported invitation kind')
    }
  }

  private async completeAccept(
    invitation: ActiveInvitation,
    subjectId: string,
    contactValue: string | undefined,
  ): Promise<AcceptAccountInvitationResult> {
    this.assertContactMatches(invitation, contactValue)

    if (invitation.status === AccountInvitationStatus.Accepted) {
      if (invitation.acceptedSubjectId === subjectId) {
        return this.loadLinkedEntity(invitation)
      }
      throw new BusinessRuleViolationError(
        'INVITATION_ALREADY_ACCEPTED',
        'This invitation was already used by another account',
      )
    }

    await this.assertInvitationTargetLinkable(invitation, subjectId)

    const result = await linkSubjectToActor(
      this.baseService,
      this.repositories,
      invitation.schoolId,
      this.buildLinkInput(invitation, subjectId),
    )

    if (result.kind !== invitation.kind)
      throw new BusinessRuleViolationError('INVITATION_TARGET_UNAVAILABLE', 'The linked profile must match the invitation role')

    await this.assignPendingOwnerIfNeeded(invitation, subjectId)

    await this.baseService.invitationDelivery.revoke(invitation.id, invitation.schoolId)

    await this.transitionInvitation(invitation, invitation.copyWith({
      status: AccountInvitationStatus.Accepted,
      acceptedAt: new Date(),
      acceptedSubjectId: subjectId,
    }))

    return result
  }

  private async requireValidInvitationId(invitationId: string): Promise<ActiveInvitation> {
    const invitation = await this.repositories.accountInvitations.findById(invitationId)
    if (!invitation) {
      throw new BusinessRuleViolationError('INVITATION_NOT_FOUND', 'Invitation not found or invalid')
    }
    return this.requireUsableInvitation(invitation)
  }

  private async requireUsableInvitation(invitation: AccountInvitation): Promise<ActiveInvitation> {
    await this.baseService.access.invitations.assertUse(invitation.id)
    assertSupportedInvitation(invitation)
    if (invitation.status === AccountInvitationStatus.Revoked || invitation.status === AccountInvitationStatus.ReissueRequired) {
      throw new BusinessRuleViolationError('INVITATION_REVOKED', 'This invitation has been revoked')
    }
    if (invitation.status === AccountInvitationStatus.Expired
      || (invitation.status === AccountInvitationStatus.Pending && invitation.expiresAt <= new Date())) {
      throw new BusinessRuleViolationError('INVITATION_EXPIRED', 'This invitation has expired')
    }
    return invitation
  }

  private assertContactMatches(invitation: AccountInvitation, contactValue: string | undefined): void {
    const email = invitation.contactChannel === AccountInvitationContactChannel.Email
    const expected = email
      ? normalizeInvitationEmail(invitation.contactValue)
      : normalizeInvitationPhone(invitation.contactValue)
    const actual = email
      ? normalizeInvitationEmail(contactValue)
      : normalizeInvitationPhone(contactValue)
    if (!expected || !actual || expected !== actual) {
      throw new BusinessRuleViolationError(
        email ? 'INVITATION_EMAIL_MISMATCH' : 'INVITATION_PHONE_MISMATCH',
        `Signed-in ${email ? 'email' : 'phone'} does not match the invitation contact`,
      )
    }
  }

  private buildLinkInput(invitation: ActiveInvitation, subjectId: string) {
    if (invitation.kind === AccountInvitationKind.Staff) {
      return { subjectId, staffMemberId: invitation.targetId }
    }
    if (invitation.kind === AccountInvitationKind.Guardian) {
      return { subjectId, guardianId: invitation.targetId }
    }
    return { subjectId, teacherId: invitation.targetId }
  }

  private async loadLinkedEntity(invitation: ActiveInvitation): Promise<AcceptAccountInvitationResult> {
    if (invitation.kind === AccountInvitationKind.Staff) {
      const staff = await this.repositories.staffMembers.findById(invitation.targetId)
      if (!staff) {
        throw new BusinessRuleViolationError('INVITATION_TARGET_NOT_FOUND', 'Staff member not found')
      }
      return { kind: 'staff', entity: staff }
    }
    if (invitation.kind === AccountInvitationKind.Guardian) {
      const guardian = await this.repositories.guardians.findById(invitation.targetId)
      if (!guardian) {
        throw new BusinessRuleViolationError('INVITATION_TARGET_NOT_FOUND', 'Guardian not found')
      }
      return { kind: 'guardian', entity: guardian }
    }
    const teacher = await this.repositories.teachers.findById(invitation.targetId)
    if (!teacher)
      throw new BusinessRuleViolationError('INVITATION_TARGET_NOT_FOUND', 'Teacher not found')
    return { kind: 'teacher', entity: teacher }
  }

  private async revokeInvitationDelivery(invitation: AccountInvitation): Promise<void> {
    await this.baseService.invitationDelivery.revoke(invitation.id, invitation.schoolId)
  }

  private async assertInvitationTargetLinkable(
    invitation: AccountInvitation,
    subjectId: string,
  ): Promise<void> {
    let existingSubjectId: string | undefined
    if (invitation.kind === AccountInvitationKind.Staff) {
      existingSubjectId = (await this.repositories.staffMembers.findById(invitation.targetId))?.subjectId
    }
    else if (invitation.kind === AccountInvitationKind.Guardian) {
      existingSubjectId = (await this.repositories.guardians.findById(invitation.targetId))?.subjectId
    }
    else if (invitation.kind === AccountInvitationKind.Teacher) {
      existingSubjectId = (await this.repositories.teachers.findById(invitation.targetId))?.subjectId
    }

    if (existingSubjectId && existingSubjectId !== subjectId) {
      throw new BusinessRuleViolationError(
        'ACTOR_SUBJECT_ALREADY_LINKED',
        'The invitation target is already linked to a different account',
      )
    }
  }

  private async assignPendingOwnerIfNeeded(
    invitation: AccountInvitation,
    subjectId: string,
  ): Promise<void> {
    if (invitation.kind !== AccountInvitationKind.Staff) {
      return
    }
    const school = await this.repositories.schools.findById(invitation.schoolId)
    if (!school || school.pendingOwnerStaffId !== invitation.targetId) {
      return
    }
    const updated = new SchoolEntity(withShortName({
      ...school.data,
      ownerSubjectId: subjectId,
      pendingOwnerStaffId: null,
    }))
    const scope = await this.baseService.access.identities.assertClaimOwner(invitation, school, updated)
    await this.repositories.schools.forAccess(scope).save(updated)
  }

  private requireStaffActorId(): string {
    if (this.baseService.actor.kind !== 'staff') {
      denyResourceAccess()
    }
    return this.baseService.actor.staffMemberId
  }

  private async requireInvitationInSchool(invitationId: string): Promise<AccountInvitation> {
    const invitation = await this.repositories.accountInvitations.findById(invitationId)
    if (!invitation || invitation.schoolId !== this.baseService.actor.schoolId) {
      denyResourceAccess()
    }
    return invitation
  }

  private async requireUnlinkedStaff(staffMemberId: string): Promise<StaffMember> {
    const staff = await this.requireStaffMemberInSchool(staffMemberId)
    if (staff.subjectId) {
      throw new BusinessRuleViolationError(
        'ACTOR_ALREADY_LINKED',
        'This staff member is already linked to an auth account',
      )
    }
    return staff
  }

  private async requireUnlinkedGuardian(guardianId: string): Promise<Guardian> {
    const guardian = await this.requireGuardianInSchool(guardianId)
    if (guardian.subjectId) {
      throw new BusinessRuleViolationError(
        'ACTOR_ALREADY_LINKED',
        'This guardian is already linked to an auth account',
      )
    }
    return guardian
  }

  private async requireUnlinkedTeacher(teacherId: string): Promise<Teacher> {
    const teacher = await this.requireTeacherInSchool(teacherId)
    if (teacher.subjectId) {
      throw new BusinessRuleViolationError(
        'ACTOR_ALREADY_LINKED',
        'This teacher is already linked to an auth account',
      )
    }
    return teacher
  }

  private async requireStaffMemberInSchool(staffMemberId: string): Promise<StaffMember> {
    const staffMember = await this.repositories.staffMembers.findById(staffMemberId)
    if (!staffMember || staffMember.schoolId !== this.baseService.actor.schoolId) {
      denyResourceAccess()
    }
    return staffMember
  }

  private async requireGuardianInSchool(guardianId: string): Promise<Guardian> {
    const guardian = await this.repositories.guardians.findById(guardianId)
    if (!guardian || guardian.schoolId !== this.baseService.actor.schoolId) {
      denyResourceAccess()
    }
    return guardian
  }

  private async requireTeacherInSchool(teacherId: string): Promise<Teacher> {
    const teacher = await this.repositories.teachers.findById(teacherId)
    if (!teacher || teacher.schoolId !== this.baseService.actor.schoolId) {
      denyResourceAccess()
    }
    return teacher
  }
}
