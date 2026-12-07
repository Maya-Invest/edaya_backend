import type { AccountInvitation, School } from '@edaya/core'
import type { AdministrationDependencies } from './context'
import type { AdministrationRecord } from './contracts'
import { randomUUID } from 'node:crypto'
import { AccountInvitationContactChannel, BusinessRuleViolationError, maskInvitationContact, Permission, StaffMember } from '@edaya/core'
import { AdministrationContext, administrationDenied } from './context'
import { invitationActionSchema, issueCreationInvitationSchema, pageInput, startTransferSchema } from './contracts'
import { AdministrationPolicy } from './policy'
import { revokeSupportGrants } from './support'

type InvitationKind = 'creation-invitation' | 'ownership-transfer'
type Invitation = AdministrationRecord<InvitationKind>
function unavailable(): never {
  throw new BusinessRuleViolationError('INVITATION_UNAVAILABLE', 'Invitation is unavailable')
}
function pending(record: Invitation | undefined): asserts record is Invitation {
  if (!record || record.data.status !== 'pending' || Date.parse(record.data.expiresAt) <= Date.now())
    unavailable()
}
export async function invitationProjection(deps: AdministrationDependencies, record: Invitation) {
  const { tokenHash: _hash, encryptedToken: _token, ...data } = record.data
  const owner = data.schoolId && data.consumedBy ? await deps.repositories.staffMembers.findOne({ schoolId: data.schoolId, subjectId: data.consumedBy }) : undefined
  return { ...data, id: record.id, revision: record.revision, createdAt: record.createdAt, expired: data.status === 'pending' && Date.parse(data.expiresAt) <= Date.now(), onboardingCompleted: !!owner?.onboardingWizardCompletedAt }
}
export class InvitationAdministration extends AdministrationContext {
  async list(raw: unknown) {
    await this.authorize(Permission.PLATFORM_INVITATION_READ)
    const input = pageInput.parse(raw)
    const records = await this.deps.store.list('creation-invitation', input)
    return Promise.all(records.map(record => invitationProjection(this.deps, record)))
  }

  async issue(raw: unknown) {
    const input = issueCreationInvitationSchema.parse(raw)
    return this.execute(input, 'platform.creation-invitation.issue', { type: 'creation-invitation', id: input.requestId }, () => this.authorize(Permission.PLATFORM_INVITATION_MANAGE), async () => {
      const user = await this.authorize(Permission.PLATFORM_INVITATION_MANAGE)
      const settings = await this.policy.settings()
      if (!settings.accountInvitationsEnabled || !settings.creationInvitationsEnabled)
        throw new BusinessRuleViolationError('INVITATION_SENDING_PAUSED', 'Invitation sending is paused')
      return this.create('creation-invitation', input, user.subjectId, settings.creationInvitationTtlDays)
    }, { auditResource: value => ({ id: value.id }), outbox: result => [{ id: randomUUID(), kind: 'administration.email', version: result.deliveryVersion, resourceType: 'creation-invitation', resourceId: result.id }] })
  }

  private async create(kind: InvitationKind, input: { email: string, locale: 'en' | 'fr', retainOutgoingStaff?: boolean }, subjectId: string, ttl: number, school?: School) {
    const id = randomUUID()
    const token = this.deps.security.generate()
    const record = await this.deps.store.put(kind, id, { email: input.email.toLowerCase(), locale: input.locale, status: 'pending', tokenHash: this.deps.security.digest(token), encryptedToken: this.deps.security.seal(`administration:${id}`, token), expiresAt: new Date(Date.now() + ttl * 86400000).toISOString(), createdBy: subjectId, admittedSubjectId: null, consumedBy: null, schoolId: school?.id ?? null, delivery: 'pending', deliveryVersion: 1, deliveryFailure: null, outgoingOwner: school?.ownerSubjectId ?? null, retainOutgoingStaff: input.retainOutgoingStaff ?? false }, 0, school?.id)
    return invitationProjection(this.deps, record)
  }

  async act(raw: unknown, kind: InvitationKind = 'creation-invitation', schoolId?: string) {
    const input = invitationActionSchema.parse(raw)
    const authorize = () => kind === 'creation-invitation' ? this.authorize(Permission.PLATFORM_INVITATION_MANAGE) : this.owner(schoolId!)
    return this.execute(input, `administration.${kind}.${input.action}`, { type: kind, id: input.id, schoolId }, authorize, async () => {
      const record = await this.deps.store.get(kind, input.id)
      if (!record || record.data.status !== 'pending' || (schoolId && record.schoolId !== schoolId))
        unavailable()
      if (record.revision !== input.revision)
        throw new BusinessRuleViolationError('ADMIN_REVISION_CONFLICT', 'Invitation changed. Reload before saving.')
      const data = { ...record.data }
      if (input.action === 'revoke') {
        data.status = 'revoked'
        data.encryptedToken = null
        data.delivery = 'superseded'
      }
      else {
        const settings = await this.policy.settings()
        if (!settings.accountInvitationsEnabled || (kind === 'creation-invitation' && !settings.creationInvitationsEnabled))
          throw new BusinessRuleViolationError('INVITATION_SENDING_PAUSED', 'Invitation sending is paused')
        const token = this.deps.security.generate()
        data.tokenHash = this.deps.security.digest(token)
        data.encryptedToken = this.deps.security.seal(`administration:${record.id}`, token)
        data.expiresAt = new Date(Date.now() + (kind === 'creation-invitation' ? settings.creationInvitationTtlDays : settings.ownershipTransferTtlDays) * 86400000).toISOString()
        data.delivery = 'pending'
        data.deliveryVersion++
        data.deliveryFailure = null
        data.admittedSubjectId = null
      }
      return invitationProjection(this.deps, await this.deps.store.put(kind, record.id, data, record.revision, record.schoolId))
    }, { lockKeys: schoolId ? [`administration:ownership:${schoolId}`] : [], outbox: result => input.action === 'resend' ? [{ id: randomUUID(), kind: 'administration.email', version: result.deliveryVersion, resourceType: kind, resourceId: result.id }] : [] })
  }

  async owner(schoolId: string) {
    const actor = this.actor
    if (actor.kind !== 'staff' || actor.schoolId !== schoolId || actor.accountKind !== 'human')
      administrationDenied()
    await this.policy.assertActive(schoolId)
    const [school, member] = await Promise.all([this.deps.repositories.schools.findById(schoolId), this.deps.repositories.staffMembers.findById(actor.staffMemberId)])
    if (!school || school.ownerSubjectId !== actor.subjectId || !member?.isActive || member.subjectId !== actor.subjectId || member.schoolId !== schoolId)
      administrationDenied()
    return school
  }

  async transfers(schoolId: string) {
    await this.owner(schoolId)
    return Promise.all((await this.deps.store.list('ownership-transfer', { schoolId, limit: 100 })).map(record => invitationProjection(this.deps, record)))
  }

  async transfer(schoolId: string, raw: unknown) {
    const input = startTransferSchema.parse(raw)
    return this.execute({ ...input, schoolId }, 'school.ownership-transfer.issue', { type: 'ownership', id: schoolId, schoolId }, () => this.owner(schoolId), async () => {
      const school = await this.owner(schoolId)
      const settings = await this.policy.settings()
      if (!settings.accountInvitationsEnabled)
        throw new BusinessRuleViolationError('INVITATION_SENDING_PAUSED', 'Invitation sending is paused')
      for (const record of await this.deps.store.list('ownership-transfer', { schoolId, limit: 100 })) {
        if (record.data.status === 'pending')
          await this.deps.store.put('ownership-transfer', record.id, { ...record.data, status: 'revoked', encryptedToken: null, delivery: 'superseded' }, record.revision, schoolId)
      }
      return this.create('ownership-transfer', input, school.ownerSubjectId!, settings.ownershipTransferTtlDays, school)
    }, { outbox: result => [{ id: randomUUID(), kind: 'administration.email', version: result.deliveryVersion, resourceType: 'ownership-transfer', resourceId: result.id }] })
  }
}

export async function reviewAdministrativeClaim(deps: AdministrationDependencies, digest: string) {
  const record = await deps.store.findInvitation(digest)
  if (!record || record.data.status === 'revoked' || Date.parse(record.data.expiresAt) <= Date.now())
    return undefined
  const school = record.schoolId ? await deps.repositories.schools.findById(record.schoolId) : undefined
  if (record.schoolId)
    await new AdministrationPolicy(deps.store).assertActive(record.schoolId)
  return { id: record.id, kind: record.data.outgoingOwner ? 'school-ownership' as const : 'school-creation' as const, channel: 'email' as const, value: record.data.email, acceptedSubjectId: record.data.admittedSubjectId ?? undefined, expiresAt: Date.parse(record.data.expiresAt), maskedContact: maskInvitationContact(record.data.email), schoolName: school?.name ?? 'EDaya' }
}
export async function redeemAdministrativeClaim(deps: AdministrationDependencies, id: string, requestId: string, prepare: (contact: Pick<AccountInvitation, 'contactChannel' | 'contactValue' | 'acceptedSubjectId'>, privileged: boolean) => Promise<string | undefined>) {
  const creation = await deps.store.get('creation-invitation', id)
  const record = creation ?? await deps.store.get('ownership-transfer', id)
  if (!record || record.data.status === 'revoked' || Date.parse(record.data.expiresAt) <= Date.now())
    unavailable()
  const kind: InvitationKind = creation ? 'creation-invitation' : 'ownership-transfer'
  const subjectId = await prepare({ contactChannel: AccountInvitationContactChannel.Email, contactValue: record.data.email, acceptedSubjectId: record.data.admittedSubjectId ?? undefined }, true)
  const resultKind = creation ? 'school-creation' as const : 'school-ownership' as const
  if (!subjectId)
    return { subjectId: undefined, kind: resultKind, schoolId: record.schoolId, creationInvitationId: creation ? id : undefined }
  const ctx = new AdministrationContext(deps, { kind: 'account', subjectId, requestId })
  const validate = async () => {
    const current = await deps.store.get(kind, id)
    if (!current || current.data.status === 'revoked' || Date.parse(current.data.expiresAt) <= Date.now() || (current.data.admittedSubjectId && current.data.admittedSubjectId !== subjectId))
      unavailable()
    if (current.schoolId)
      await ctx.policy.assertActive(current.schoolId)
    return current
  }
  return ctx.execute({ requestId, id, subjectId }, `school.${kind}.accept`, { type: kind, id, schoolId: record.schoolId }, validate, async () => {
    const current = await validate()
    if (current.data.status === 'consumed') {
      const school = current.data.schoolId ? await deps.repositories.schools.findById(current.data.schoolId) : undefined
      if (current.data.consumedBy !== subjectId || school?.ownerSubjectId !== subjectId)
        unavailable()
      return { subjectId, kind: resultKind, schoolId: school.id, creationInvitationId: creation ? id : undefined }
    }
    if (creation) {
      await deps.store.put(kind, id, { ...current.data, admittedSubjectId: subjectId }, current.revision, current.schoolId)
    }
    else {
      pending(current)
      const school = await deps.repositories.schools.findById(current.schoolId!)
      if (!school || school.ownerSubjectId !== current.data.outgoingOwner || school.ownerSubjectId === subjectId)
        unavailable()
      const members = await deps.repositories.staffMembers.list({ schoolId: school.id, subjectId })
      if (members.some(member => !member.isActive || member.accountKind !== 'human'))
        throw new BusinessRuleViolationError('TRANSFER_MEMBERSHIP_INACTIVE', 'Recipient membership must be resolved before accepting ownership')
      const member = members[0] ?? new StaffMember({ id: randomUUID(), schoolId: school.id, subjectId, email: current.data.email, firstName: 'Owner', lastName: 'Account', accountKind: 'human', isActive: true })
      await deps.repositories.staffMembers.save(member)
      await deps.repositories.schools.save(school.copyWith({ ownerSubjectId: subjectId, pendingOwnerStaffId: undefined }))
      if (!current.data.retainOutgoingStaff) {
        for (const outgoing of await deps.repositories.staffMembers.list({ schoolId: school.id, subjectId: current.data.outgoingOwner! }))
          await deps.repositories.staffMembers.save(outgoing.copyWith({ isActive: false }))
      }
      await revokeSupportGrants(deps, grant => grant.data.schoolId === school.id)
      await deps.store.put(kind, id, { ...current.data, admittedSubjectId: subjectId, consumedBy: subjectId, status: 'consumed', encryptedToken: null }, current.revision, school.id)
    }
    return { subjectId, kind: resultKind, schoolId: current.schoolId, creationInvitationId: creation ? id : undefined }
  }, { lockKeys: record.schoolId ? [`administration:ownership:${record.schoolId}`, `school:${record.schoolId}`] : [] })
}
