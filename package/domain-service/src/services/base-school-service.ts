import type { AccessPolicies, SchoolScopedActorMetadata } from '@edaya/authorization'
import type { AtomicExecutionPort, DocumentRendererPort, FileStoragePort, InvitationDeliveryPort, NotificationGatewayPort } from '@edaya/core'
import type { SchoolRepositories } from '../ports/school-repositories'
import type { CoreEntityServices } from './runtime/core-entity-catalog'
import type { ServiceArgs } from './service-args'
import { createAccessPolicies } from '@edaya/authorization'
import { DEFAULT_PROFILE_PHOTO_MAX_BYTES, noOpInvitationDeliveryPort } from '@edaya/core'
import { AdministrationPolicy } from '../capabilities/administration/policy'
import { transientInvitationSecurity } from '../capabilities/invitations/invitation-code'
import { NotificationTemplateService } from '../capabilities/notifications/templates/notification-template-service'
import { CommandExecution } from './commands/command-execution'

import { createCoreEntityServices } from './runtime/core-entity-catalog'

export class BaseSchoolService {
  readonly actor: SchoolScopedActorMetadata
  readonly repositories: SchoolRepositories
  readonly access: AccessPolicies
  readonly durableWork?: ServiceArgs['durableWork']
  readonly atomicExecution: AtomicExecutionPort
  readonly notificationGateway: NotificationGatewayPort
  readonly fileStorage: FileStoragePort
  readonly invitationDelivery: InvitationDeliveryPort
  readonly templateService: NotificationTemplateService
  readonly authContactResolver?: import('@edaya/core').AuthContactResolverPort
  readonly invitationSecurity: NonNullable<ServiceArgs['invitationSecurity']>

  readonly accountInvitationsEnabled: boolean
  readonly profilePhotoMaxBytes: number
  readonly documentRenderer?: DocumentRendererPort
  readonly entities: CoreEntityServices
  private readonly journal: ServiceArgs['commandJournal']

  get commandExecution(): CommandExecution {
    if (!this.journal)
      throw new Error('Reliable commands require a transactional command journal')
    return new CommandExecution(this.atomicExecution, this.journal)
  }

  /** Service instances are request/job scoped; persistent policy failures are never hidden. */
  async operationalPolicy() {
    if (this.repositories.administration)
      return new AdministrationPolicy(this.repositories.administration).assertActive(this.actor.schoolId)
    // Standalone domain fixtures have no persistent administration composition.
    return { active: true, profilePhotoMaxBytes: this.profilePhotoMaxBytes, accountInvitationsEnabled: this.accountInvitationsEnabled, automaticInvitations: this.accountInvitationsEnabled, accountInvitationTtlDays: 7, teacherCodes: true }
  }

  constructor(args: ServiceArgs) {
    this.actor = args.actor
    this.repositories = args.repositories
    this.access = createAccessPolicies({ actor: args.actor, repositories: args.repositories })
    this.atomicExecution = args.atomicExecution
    this.durableWork = args.durableWork
    this.journal = args.commandJournal
    this.notificationGateway = args.notificationGateway
    this.fileStorage = args.fileStorage
    this.invitationDelivery = args.invitationDelivery ?? noOpInvitationDeliveryPort
    this.templateService = args.templateService ?? new NotificationTemplateService(args.repositories)
    this.authContactResolver = args.authContactResolver
    this.invitationSecurity = args.invitationSecurity ?? transientInvitationSecurity

    this.accountInvitationsEnabled = args.accountInvitationsEnabled ?? true
    this.profilePhotoMaxBytes = args.profilePhotoMaxBytes ?? DEFAULT_PROFILE_PHOTO_MAX_BYTES
    this.documentRenderer = args.documentRenderer
    this.entities = createCoreEntityServices({ ...args, templateService: this.templateService })
  }
}
