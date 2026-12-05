import type { PlatformUser as PlatformUserType } from '@edaya/core'
import { BusinessRuleViolationError, Permission, PlatformUser } from '@edaya/core'
import { createPlatformUser } from './access'
import { AdministrationContext, administrationDenied } from './context'
import { createOperatorSchema, updateOperatorSchema } from './contracts'
import { revokeSupportGrants } from './support'

export function operatorProjection(user: PlatformUserType) {
  return { id: user.id, subjectId: user.subjectId, email: user.email, permissions: user.permissions, isActive: user.isActive, revision: user.revision, createdBySubjectId: user.createdBySubjectId, createdAt: user.createdAt.toISOString(), updatedAt: user.updatedAt.toISOString() }
}
export class OperatorAdministration extends AdministrationContext {
  async create(raw: unknown) {
    const input = createOperatorSchema.parse(raw)
    await this.authorize(Permission.PLATFORM_USER_MANAGE)
    const identity = await this.deps.accounts?.find(input.email)
    if (!identity || identity.status !== 'active')
      throw new BusinessRuleViolationError('PLATFORM_IDENTITY_REQUIRED', 'Create an identity before granting operator access')
    return this.execute(input, 'platform.operator.create', { type: 'operator', id: identity.subjectId }, () => this.authorize(Permission.PLATFORM_USER_MANAGE), async () => {
      if (this.actor.kind !== 'platform')
        administrationDenied()
      return operatorProjection(await createPlatformUser(this.deps.repositories.platformUsers, this.actor, { ...input, subjectId: identity.subjectId }, this.deps.atomic))
    })
  }

  async update(raw: unknown) {
    const input = updateOperatorSchema.parse(raw)
    return this.execute(input, 'platform.operator.update', { type: 'operator', id: input.id, reason: input.reason }, () => this.authorize(Permission.PLATFORM_USER_MANAGE), async () => {
      const caller = await this.authorize(Permission.PLATFORM_USER_MANAGE)
      const target = await this.deps.repositories.platformUsers.findById(input.id)
      if (!target)
        throw new BusinessRuleViolationError('PLATFORM_USER_NOT_FOUND', 'Operator not found')
      if (target.id === caller.id)
        throw new BusinessRuleViolationError('PLATFORM_USER_SELF_EDIT', 'Another operator must change your permissions or active status')
      if (target.revision !== input.revision)
        throw new BusinessRuleViolationError('ADMIN_REVISION_CONFLICT', 'Operator changed. Reload before saving.')
      if (input.permissions.some(permission => !caller.permissions.includes(permission)))
        administrationDenied()
      const updated = new PlatformUser({ ...target.data, permissions: input.permissions, isActive: input.active, revision: target.revision + 1, updatedAt: new Date() })
      const users = await this.deps.repositories.platformUsers.list()
      if (![...users.filter(user => user.id !== target.id), updated].some(user => user.isActive && user.permissions.includes(Permission.PLATFORM_USER_MANAGE)))
        throw new BusinessRuleViolationError('PLATFORM_LAST_MANAGER', 'Keep at least one active operator manager')
      await this.deps.repositories.platformUsers.save(updated)
      if (!updated.isActive || !updated.permissions.includes(Permission.PLATFORM_SUPPORT_ACCESS))
        await revokeSupportGrants(this.deps, grant => grant.data.operatorId === updated.id)
      return operatorProjection(updated)
    })
  }
}
