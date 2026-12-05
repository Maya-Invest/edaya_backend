import type { AtomicExecutionPort, CommandJson, CommandOutboxFact, PlatformAction } from '@edaya/core'
import type { SchoolRepositories } from '../../ports/school-repositories'
import type { CommandExecution } from '../../services/commands/command-execution'
import type { InvitationSecurity } from '../invitations/invitation-code'
import type { ActorMetadata, SchoolScopedActorMetadata } from './access'
import type { AccountAdministrationPort, AdministrationMailPort, AdministrationStore } from './ports'
import { AuthorizationError, AuthorizationErrorCode } from '@edaya/core'
import { PlatformPolicies } from './access'
import { AdministrationPolicy } from './policy'

export interface AdministrationDependencies {
  store: AdministrationStore
  repositories: Pick<SchoolRepositories, 'platformUsers' | 'schools' | 'staffMembers' | 's2sClients' | 'academicYears' | 'gradeLevels' | 'classGroups' | 'teachers' | 'students' | 'guardians' | 'staffPermissionAssignments'>
  atomic: AtomicExecutionPort
  commands: CommandExecution
  security: InvitationSecurity
  authorizeSchoolManager: (actor: SchoolScopedActorMetadata) => Promise<void>
  accounts?: AccountAdministrationPort
  mail?: AdministrationMailPort
}
export function administrationDenied(): never {
  throw new AuthorizationError(AuthorizationErrorCode.Forbidden)
}
export type AdministrationActor = ActorMetadata | { kind: 'account', subjectId: string, requestId: string, email?: string, emailVerified?: boolean }
export class AdministrationContext {
  readonly policy: AdministrationPolicy
  constructor(readonly deps: AdministrationDependencies, readonly actor: AdministrationActor) {
    this.policy = new AdministrationPolicy(deps.store)
  }

  async authorize(permission: PlatformAction) {
    return this.authorizeAny([permission])
  }

  async authorizeAny(permissions: PlatformAction[]) {
    if (this.actor.kind === 'account')
      administrationDenied()
    const user = await new PlatformPolicies(this.actor, this.deps.repositories.platformUsers).currentUser()
    if (!permissions.some(p => user.permissions.includes(p)))
      administrationDenied()
    return user
  }

  async schoolManager(schoolId: string, allowSuspendedOwner = false) {
    const actor = this.actor
    if (actor.kind !== 'staff' || actor.accountKind !== 'human' || actor.schoolId !== schoolId)
      administrationDenied()
    const [school, member] = await Promise.all([this.deps.repositories.schools.findById(schoolId), this.deps.repositories.staffMembers.findById(actor.staffMemberId)])
    if (!school || !member?.isActive || member.subjectId !== actor.subjectId || member.schoolId !== schoolId)
      administrationDenied()
    if (!allowSuspendedOwner || school.ownerSubjectId !== actor.subjectId)
      await this.policy.assertActive(schoolId)
    if (school.ownerSubjectId !== actor.subjectId)
      await this.deps.authorizeSchoolManager(actor)
    return school
  }

  execute<T, I extends { requestId: string }>(input: I, action: string, resource: { type: string, id: string, schoolId?: string, reason?: string }, authorize: () => Promise<unknown>, work: () => Promise<T>, options: { outbox?: (value: T) => readonly CommandOutboxFact[], replay?: (stored: T) => Promise<T>, lockKeys?: string[], auditResource?: (value: T) => { id: string, schoolId?: string } } = {}) {
    return this.deps.commands.execute<T, CommandJson>({
      scope: { scope: 'platform', command: action, callerId: this.actor.kind === 'system' ? `system:${this.actor.systemId}` : this.actor.subjectId, requestId: input.requestId },
      input,
      resultMode: 'ordinary',
      lockKeys: ['platform-users', `administration:${resource.type}:${resource.id}`, ...options.lockKeys ?? []],
      authorize: async () => { await authorize() },
      execute: work,
      persistResult: value => JSON.parse(JSON.stringify(value)) as CommandJson,
      replay: stored => options.replay ? options.replay(stored as T) : Promise.resolve(stored as T),
      audit: (value) => {
        const target = options.auditResource?.(value) ?? resource
        return [{ event: action, resourceType: resource.type, resourceId: target.id, schoolId: target.schoolId, reason: resource.reason }]
      },
      outbox: options.outbox,
    })
  }
}
