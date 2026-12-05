import type { School } from '@edaya/core'
import { BusinessRuleViolationError, Permission } from '@edaya/core'
import { AdministrationContext } from './context'
import { lookupQuery, pageInput, saveOrganizationSchema, schoolDirectoryQuery, updateSchoolPolicySchema } from './contracts'
import { initialSchoolPolicy } from './policy'
import { revokeSupportGrants } from './support'

export class SchoolAdministration extends AdministrationContext {
  async describe(school: School) {
    const [saved, effective, owner] = await Promise.all([
      this.deps.store.get('school', school.id),
      this.policy.school(school.id),
      school.ownerSubjectId ? this.deps.repositories.staffMembers.findOne({ schoolId: school.id, subjectId: school.ownerSubjectId, accountKind: 'human' }) : undefined,
    ])
    return { id: school.id, name: school.name, shortName: school.shortName ?? '', country: school.country ?? null, city: school.city ?? null, ownerSubjectId: school.ownerSubjectId ?? null, createdAt: school.createdAt.toISOString(), revision: saved?.revision ?? 0, policy: saved?.data ?? initialSchoolPolicy, effective, onboardingCompleted: Boolean(owner?.onboardingWizardCompletedAt), onboardingStep: owner?.onboardingMaxReachedStep ?? 1 }
  }

  async list(raw: unknown) {
    await this.authorize(Permission.PLATFORM_SCHOOL_READ)
    const result = await this.deps.store.directory(schoolDirectoryQuery.parse(raw))
    const items = await Promise.all(result.items.map(async (identity) => {
      const school = await this.deps.repositories.schools.findById(identity.id)
      if (!school)
        throw new BusinessRuleViolationError('SCHOOL_NOT_FOUND', 'School directory changed. Reload the list.')
      return this.describe(school)
    }))
    return { ...result, items }
  }

  async lookup(raw: unknown) {
    await this.authorizeAny([Permission.PLATFORM_SCHOOL_READ, Permission.PLATFORM_OPERATIONS_READ, Permission.PLATFORM_AUDIT_READ, Permission.PLATFORM_NOTIFICATION_LOG_READ, Permission.PLATFORM_SUPPORT_MANAGE, Permission.S2S_CLIENT_READ, Permission.S2S_CLIENT_MANAGE])
    return this.deps.store.directory(lookupQuery.parse(raw))
  }

  async update(raw: unknown) {
    const input = updateSchoolPolicySchema.parse(raw)
    return this.execute(input, 'platform.school.update', { type: 'school', id: input.schoolId, schoolId: input.schoolId, reason: input.reason }, () => this.authorize(Permission.PLATFORM_SCHOOL_MANAGE), async () => {
      const school = await this.deps.repositories.schools.findById(input.schoolId)
      if (!school)
        throw new BusinessRuleViolationError('SCHOOL_NOT_FOUND', 'School not found')
      const saved = await this.deps.store.get('school', school.id)
      if (input.organizationId) {
        const group = await this.deps.store.get('organization', input.organizationId)
        if (!group || group.data.archived)
          throw new BusinessRuleViolationError('ORGANIZATION_UNAVAILABLE', 'Choose an active organization')
      }
      await this.deps.store.put('school', school.id, { ...saved?.data ?? initialSchoolPolicy, active: input.active, reason: input.reason, organizationId: input.organizationId }, input.revision, school.id)
      if (!input.active)
        await revokeSupportGrants(this.deps, grant => grant.data.schoolId === school.id)
      return this.describe(school)
    }, { lockKeys: ['administration:organizations'] })
  }

  async organizations(raw: unknown) {
    await this.authorize(Permission.PLATFORM_ORGANIZATION_READ)
    const input = pageInput.parse(raw)
    const rows = await this.deps.store.list('organization', input)
    return { items: rows.map(row => ({ id: row.id, revision: row.revision, createdAt: row.createdAt, ...row.data })), offset: input.offset }
  }

  async saveOrganization(raw: unknown) {
    const input = saveOrganizationSchema.parse(raw)
    return this.execute(input, 'platform.organization.save', { type: 'organization', id: input.id }, () => this.authorize(Permission.PLATFORM_ORGANIZATION_MANAGE), async () => {
      if (input.organization.archived) {
        // Traverse bounded pages so groups larger than a single page cannot be archived accidentally.
        for (let offset = 0; ; offset += 100) {
          const schools = await this.deps.store.list('school', { offset, limit: 100 })
          if (schools.some(row => row.data.organizationId === input.id))
            throw new BusinessRuleViolationError('ORGANIZATION_NOT_EMPTY', 'Remove all schools before archiving an organization')
          if (schools.length < 100)
            break
        }
      }
      const saved = await this.deps.store.put('organization', input.id, input.organization, input.revision)
      return { id: saved.id, revision: saved.revision, createdAt: saved.createdAt, ...saved.data }
    }, { lockKeys: ['administration:organizations'] })
  }
}
