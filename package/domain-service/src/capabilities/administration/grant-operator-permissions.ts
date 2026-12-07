import type { PlatformUserRepository } from '@edaya/core'
import type { CommandExecution } from '../../services/commands/command-execution'
import { ALL_PLATFORM_PERMISSIONS, BusinessRuleViolationError, PlatformUser } from '@edaya/core'
import { z } from 'zod'
import { boundedId, reason } from './contracts'

const inputSchema = z.object({ requestId: boundedId, operatorIds: z.array(boundedId).min(1).max(100), permissions: z.array(z.enum(ALL_PLATFORM_PERMISSIONS)).min(1), reason }).strict()
/** Explicit trusted CLI migration, independent of ordinary verified-email bootstrap. */
export async function grantReviewedOperatorPermissions(users: PlatformUserRepository, commands: CommandExecution, raw: unknown) {
  const input = inputSchema.parse(raw)
  return commands.execute({
    scope: { scope: 'platform', command: 'platform.operator.reviewed-grant', callerId: 'system:reviewed-operator-grant', requestId: input.requestId },
    input,
    resultMode: 'ordinary',
    lockKeys: ['platform-users'],
    authorize: async () => {
      for (const id of input.operatorIds) {
        if (!(await users.findById(id))?.isActive)
          throw new BusinessRuleViolationError('PLATFORM_USER_UNAVAILABLE', 'Every reviewed operator must exist and be active')
      }
    },
    execute: async () => {
      const changed: string[] = []
      for (const id of [...new Set(input.operatorIds)]) {
        const user = (await users.findById(id))!
        if (input.permissions.every(permission => user.permissions.includes(permission)))
          continue
        await users.save(new PlatformUser({ ...user.data, permissions: [...new Set([...user.permissions, ...input.permissions])], revision: user.revision + 1, updatedAt: new Date() }))
        changed.push(id)
      }
      return { changed }
    },
    persistResult: result => result,
    replay: async result => result,
    audit: () => input.operatorIds.map(id => ({ event: 'platform.operator.reviewed-grant', resourceType: 'operator', resourceId: id, reason: input.reason })),
  })
}
