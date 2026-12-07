import type { AdministrationDependencies } from './context'
import type { AdministrationRecord } from './contracts'
import { randomUUID } from 'node:crypto'
import { BusinessRuleViolationError, Permission } from '@edaya/core'
import { AdministrationContext, administrationDenied } from './context'
import { createSupportCaseSchema, decideSupportGrantSchema, pageInput, readSupportSchema, replySupportCaseSchema, requestSupportGrantSchema, supportListQuery, updateSupportCaseSchema } from './contracts'

function caseProjection(record: AdministrationRecord<'support-case'>, internal: boolean) {
  return { ...record.data, replies: record.data.replies.filter(reply => internal || !reply.internal), id: record.id, revision: record.revision, createdAt: record.createdAt, updatedAt: record.updatedAt }
}
function grantProjection(record: AdministrationRecord<'support-grant'>) {
  return { ...record.data, id: record.id, revision: record.revision, createdAt: record.createdAt }
}
export async function revokeSupportGrants(deps: AdministrationDependencies, matches: (record: AdministrationRecord<'support-grant'>) => boolean) {
  for (let offset = 0; ; offset += 100) {
    const records = await deps.store.list('support-grant', { limit: 100, offset })
    for (const record of records) {
      if (record.data.status !== 'revoked' && matches(record))
        await deps.store.put('support-grant', record.id, { ...record.data, status: 'revoked' }, record.revision, record.schoolId)
    }
    if (records.length < 100)
      break
  }
}
export class SupportAdministration extends AdministrationContext {
  async schoolContext(schoolId: string) {
    const school = await this.schoolManager(schoolId, true)
    return { schoolId, isOwner: this.actor.kind === 'staff' && school.ownerSubjectId === this.actor.subjectId, active: (await this.policy.school(schoolId)).active }
  }

  private async access(schoolId: string, write: boolean) {
    if (this.actor.kind === 'platform')
      return this.authorize(write ? Permission.PLATFORM_SUPPORT_MANAGE : Permission.PLATFORM_SUPPORT_READ)
    return this.schoolManager(schoolId, true)
  }

  async list(raw: unknown, schoolId?: string) {
    const input = supportListQuery.parse(raw)
    if (schoolId)
      await this.schoolManager(schoolId, true)
    else await this.authorize(Permission.PLATFORM_SUPPORT_READ)
    return Promise.all((await this.deps.store.list('support-case', { ...input, schoolId })).map(record => caseProjection(record, this.actor.kind === 'platform')))
  }

  async create(raw: unknown) {
    const input = createSupportCaseSchema.parse(raw)
    return this.execute(input, 'support.case.create', { type: 'support-case', id: input.requestId, schoolId: input.schoolId }, () => this.access(input.schoolId, true), async () => {
      if (!await this.deps.repositories.schools.findById(input.schoolId))
        administrationDenied()
      if (this.actor.kind === 'system')
        administrationDenied()
      return caseProjection(await this.deps.store.put('support-case', randomUUID(), { schoolId: input.schoolId, subject: input.subject, description: input.description, assigneeId: null, priority: 'normal', status: 'open', createdBy: this.actor.subjectId, replies: [] }, 0, input.schoolId), this.actor.kind === 'platform')
    }, { auditResource: value => ({ id: value.id, schoolId: value.schoolId }) })
  }

  async update(raw: unknown) {
    const input = updateSupportCaseSchema.parse(raw)
    return this.execute(input, 'support.case.update', { type: 'support-case', id: input.id }, () => this.authorize(Permission.PLATFORM_SUPPORT_MANAGE), async () => {
      const record = await this.requireCase(input.id)
      if (input.assigneeId) {
        const assignee = await this.deps.repositories.platformUsers.findById(input.assigneeId)
        if (!assignee?.isActive || !assignee.permissions.includes(Permission.PLATFORM_SUPPORT_READ))
          throw new BusinessRuleViolationError('SUPPORT_ASSIGNEE_UNAVAILABLE', 'Choose an active support operator')
      }
      const saved = await this.deps.store.put('support-case', record.id, { ...record.data, assigneeId: input.assigneeId, priority: input.priority, status: input.status }, input.revision, record.schoolId)
      if (['closed', 'resolved'].includes(input.status))
        await revokeSupportGrants(this.deps, grant => grant.data.caseId === record.id)
      return caseProjection(saved, true)
    }, { auditResource: value => ({ id: value.id, schoolId: value.schoolId }) })
  }

  async reply(raw: unknown) {
    const input = replySupportCaseSchema.parse(raw)
    const authorize = async () => this.access((await this.requireCase(input.id)).data.schoolId, true)
    return this.execute(input, 'support.case.reply', { type: 'support-case', id: input.id }, authorize, async () => {
      const record = await this.requireCase(input.id)
      if (this.actor.kind === 'system' || (input.internal && this.actor.kind !== 'platform'))
        administrationDenied()
      const saved = await this.deps.store.put('support-case', record.id, { ...record.data, replies: [...record.data.replies, { id: randomUUID(), authorId: this.actor.subjectId, text: input.text, internal: input.internal, createdAt: new Date().toISOString() }] }, input.revision, record.schoolId)
      return caseProjection(saved, this.actor.kind === 'platform')
    }, { auditResource: value => ({ id: value.id, schoolId: value.schoolId }) })
  }

  private async requireCase(id: string) {
    const record = await this.deps.store.get('support-case', id)
    if (!record)
      throw new BusinessRuleViolationError('SUPPORT_CASE_UNAVAILABLE', 'Case unavailable')
    return record
  }

  async grants(raw: unknown, schoolId?: string) {
    const input = pageInput.parse(raw)
    if (schoolId)
      await this.schoolManager(schoolId, true)
    else await this.authorize(Permission.PLATFORM_SUPPORT_READ)
    return (await this.deps.store.list('support-grant', { ...input, schoolId })).map(grantProjection)
  }

  async requestGrant(raw: unknown) {
    const input = requestSupportGrantSchema.parse(raw)
    return this.execute(input, 'support.access.request', { type: 'support-grant', id: input.requestId }, () => this.authorize(Permission.PLATFORM_SUPPORT_ACCESS), async () => {
      const operator = await this.authorize(Permission.PLATFORM_SUPPORT_ACCESS)
      const support = await this.requireCase(input.caseId)
      await this.policy.assertActive(support.data.schoolId)
      const school = await this.deps.repositories.schools.findById(support.data.schoolId)
      if (!school?.ownerSubjectId || ['resolved', 'closed'].includes(support.data.status))
        administrationDenied()
      return grantProjection(await this.deps.store.put('support-grant', randomUUID(), { schoolId: school.id, caseId: support.id, operatorId: operator.id, actions: [...new Set(input.actions)], status: 'requested', expiresAt: new Date(Date.now() + input.minutes * 60000).toISOString(), ownerSubjectId: school.ownerSubjectId, approvedAt: null }, 0, school.id))
    }, { auditResource: value => ({ id: value.id, schoolId: value.schoolId }) })
  }

  async decideGrant(raw: unknown) {
    const input = decideSupportGrantSchema.parse(raw)
    const authorize = async () => {
      const record = await this.deps.store.get('support-grant', input.id)
      if (!record)
        administrationDenied()
      if (input.decision === 'revoke' && this.actor.kind === 'platform') {
        const operator = await this.authorize(Permission.PLATFORM_SUPPORT_ACCESS)
        if (operator.id !== record.data.operatorId)
          administrationDenied()
      }
      else {
        const school = await this.schoolManager(record.data.schoolId, true)
        if (this.actor.kind !== 'staff' || school.ownerSubjectId !== this.actor.subjectId || record.data.ownerSubjectId !== this.actor.subjectId)
          administrationDenied()
      }
      return record
    }
    return this.execute(input, 'support.access.decide', { type: 'support-grant', id: input.id }, authorize, async () => {
      const record = await authorize()
      if (input.decision === 'approve') {
        await this.policy.assertActive(record.data.schoolId)
        const operator = await this.deps.repositories.platformUsers.findById(record.data.operatorId)
        if (record.data.status !== 'requested' || Date.parse(record.data.expiresAt) <= Date.now() || !operator?.isActive || !operator.permissions.includes(Permission.PLATFORM_SUPPORT_ACCESS) || ['closed', 'resolved'].includes((await this.requireCase(record.data.caseId)).data.status))
          administrationDenied()
      }
      return grantProjection(await this.deps.store.put('support-grant', record.id, { ...record.data, status: input.decision === 'approve' ? 'approved' : 'revoked', approvedAt: input.decision === 'approve' ? new Date().toISOString() : record.data.approvedAt }, input.revision, record.schoolId))
    }, { auditResource: value => ({ id: value.id, schoolId: value.schoolId }) })
  }

  async read(raw: unknown) {
    const input = readSupportSchema.parse(raw)
    const authorize = async () => {
      const operator = await this.authorize(Permission.PLATFORM_SUPPORT_ACCESS)
      const grant = await this.deps.store.get('support-grant', input.grantId)
      if (!grant || grant.data.status !== 'approved' || grant.data.operatorId !== operator.id || !grant.data.actions.includes(input.action) || Date.parse(grant.data.expiresAt) <= Date.now())
        administrationDenied()
      await this.policy.assertActive(grant.data.schoolId)
      const school = await this.deps.repositories.schools.findById(grant.data.schoolId)
      if (!school || school.ownerSubjectId !== grant.data.ownerSubjectId || ['closed', 'resolved'].includes((await this.requireCase(grant.data.caseId)).data.status))
        administrationDenied()
      // This validated support actor is accepted only by the three projections below.
      return { actor: { kind: 'support' as const, operatorId: operator.id, schoolId: school.id, grantId: grant.id, caseId: grant.data.caseId, action: input.action }, school }
    }
    return this.execute(input, 'support.access.read', { type: 'support-grant', id: input.grantId }, authorize, async () => {
      const { actor, school } = await authorize()
      const base = { schoolId: school.id, action: actor.action }
      if (actor.action === 'school.summary')
        return { ...base, summary: { name: school.name, country: school.country ?? null, city: school.city ?? null }, structure: null, onboarding: null }
      if (actor.action === 'school.structure')
        return { ...base, summary: null, structure: { academicYears: await this.deps.repositories.academicYears.count({ schoolId: school.id }), gradeLevels: await this.deps.repositories.gradeLevels.count({ schoolId: school.id }), classGroups: await this.deps.repositories.classGroups.count({ schoolId: school.id }) }, onboarding: null }
      const owner = await this.deps.repositories.staffMembers.findOne({ schoolId: school.id, subjectId: school.ownerSubjectId! })
      return { ...base, summary: null, structure: null, onboarding: { completed: !!owner?.onboardingWizardCompletedAt, step: owner?.onboardingMaxReachedStep ?? 1 } }
    }, { auditResource: value => ({ id: input.grantId, schoolId: value.schoolId }), replay: async () => { throw new BusinessRuleViolationError('SUPPORT_READ_REQUIRES_NEW_REQUEST', 'Read again with a new request identifier') } })
  }
}
