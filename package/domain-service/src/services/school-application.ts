import type { ActorMetadata } from '@edaya/authorization'
import type { AccountInvitation, AtomicExecutionPort, DurableWorkPort, FileStoragePort } from '@edaya/core'
import type { AccountAdministrationPort, AdministrationActor, AdministrationMailPort } from '../capabilities/administration'
import type { SchoolRepositories } from '../ports/school-repositories'
import type { ServiceArgs } from './service-args'
import { AuthorizationError, AuthorizationErrorCode, createSystemActorMetadata, isSchoolScopedActor } from '@edaya/authorization'
import { AccountInvitationKind, AccountInvitationStatus, maskInvitationContact } from '@edaya/core'
import { AdministrationPolicy, drainAdministrationMail, IntegrationAdministration, InvitationAdministration, OperationsAdministration, OperatorAdministration, redeemAdministrativeClaim, reviewAdministrativeClaim, SchoolAdministration, SettingsAdministration, SupportAdministration } from '../capabilities/administration'
import { transientInvitationSecurity } from '../capabilities/invitations/invitation-code'
import { staffInvitationRequiresTotp } from '../capabilities/invitations/staff-invitation-requires-totp'
import { deliveryTrend, getPlatformNotificationDeliveryInspection, listPlatformNotificationDeliveries } from '../capabilities/notifications/inspection/platform-inspection'
import { CommandExecution } from './commands/command-execution'
import { SchoolService } from './school-service'

export type SchoolApplicationArgs = Omit<ServiceArgs, 'actor'>

export class SchoolApplication {
  private readonly args: SchoolApplicationArgs

  constructor(args: SchoolApplicationArgs) {
    this.args = args
  }

  get administrationPolicy() {
    if (!this.repositories.administration)
      throw new Error('Administration store unavailable')
    return new AdministrationPolicy(this.repositories.administration)
  }

  private administrationDependencies(accounts?: AccountAdministrationPort, mail?: AdministrationMailPort) {
    const store = this.repositories.administration
    if (!store)
      throw new Error('Administration store unavailable')
    return { store, repositories: this.repositories, atomic: this.atomicExecution, commands: this.commandExecution, security: this.args.invitationSecurity ?? transientInvitationSecurity, authorizeSchoolManager: (actor: import('@edaya/authorization').SchoolScopedActorMetadata) => this.forActor(actor).baseService.access.staffPermissions.assertConfigure(), accounts, mail }
  }

  administration(actor: AdministrationActor, accounts?: AccountAdministrationPort, mail?: AdministrationMailPort) {
    const deps = this.administrationDependencies(accounts, mail)
    return { operators: new OperatorAdministration(deps, actor), settings: new SettingsAdministration(deps, actor), schools: new SchoolAdministration(deps, actor), invitations: new InvitationAdministration(deps, actor), support: new SupportAdministration(deps, actor), operations: new OperationsAdministration(deps, actor), integrations: new IntegrationAdministration(deps, actor) }
  }

  drainAdministrationMail(mail: AdministrationMailPort) {
    return drainAdministrationMail(this.administrationDependencies(undefined, mail))
  }

  get importPersistence(): import('@edaya/core').ImportPersistencePort {
    if (!this.args.importPersistence)
      throw new Error('Import persistence is not configured')
    return this.args.importPersistence
  }

  get repositories(): SchoolRepositories {
    return this.args.repositories
  }

  get atomicExecution(): AtomicExecutionPort {
    if (!this.args.atomicExecution)
      throw new Error('Application writes require atomic execution')
    return this.args.atomicExecution
  }

  get fileStorage(): FileStoragePort {
    return this.args.fileStorage
  }

  get commandExecution(): CommandExecution {
    if (!this.args.commandJournal)
      throw new Error('Reliable commands require a transactional command journal')
    return new CommandExecution(this.atomicExecution, this.args.commandJournal)
  }

  get durableWork(): DurableWorkPort {
    if (!this.args.durableWork)
      throw new Error('Durable dispatch requires a persistent work store')
    return this.args.durableWork
  }

  /** Cross-school delivery inspection for platform operators; each read is audited. */
  deliveryTrend(actor: ActorMetadata, days: 7 | 30) {
    return deliveryTrend({ actor, repositories: this.repositories, notificationGateway: this.args.notificationGateway }, days)
  }

  listPlatformNotificationDeliveries(actor: ActorMetadata, input: Parameters<typeof listPlatformNotificationDeliveries>[1]) {
    return listPlatformNotificationDeliveries({ actor, repositories: this.repositories, notificationGateway: this.args.notificationGateway }, input)
  }

  getPlatformNotificationDeliveryInspection(actor: ActorMetadata, input: Parameters<typeof getPlatformNotificationDeliveryInspection>[1]) {
    return getPlatformNotificationDeliveryInspection({ actor, repositories: this.repositories, notificationGateway: this.args.notificationGateway }, input)
  }

  forActor(actor: ActorMetadata): SchoolService {
    if (!isSchoolScopedActor(actor)) {
      throw new AuthorizationError(AuthorizationErrorCode.Forbidden, 'Platform actors are not school-scoped')
    }
    return new SchoolService({ ...this.args, actor })
  }

  async accountRequiresPrivilegedTotp(accountId: string): Promise<boolean> {
    const repos = this.repositories
    // Runs on every privileged sign-in: independent reads go out together, and each school membership is checked in parallel.
    const [platformUser, ownedSchool, staff] = await Promise.all([
      repos.platformUsers.findBySubjectId(accountId),
      repos.schools.findOne({ ownerSubjectId: accountId }),
      repos.staffMembers.list({ subjectId: accountId, isActive: true, accountKind: 'human' }),
    ])
    if (platformUser?.isActive || ownedSchool)
      return true
    return (await Promise.all(staff.map(member => staffInvitationRequiresTotp(repos, member.schoolId, member.id)))).some(Boolean)
  }

  async reviewInvitationClaim(digest: string) {
    const invitation = await this.repositories.accountInvitations.findByTokenHash(digest)
    if (!invitation && this.repositories.administration)
      return reviewAdministrativeClaim(this.administrationDependencies(), digest)
    if (!invitation || invitation.kind === 'student' || invitation.expiresAt.getTime() <= Date.now()
      || (!invitation.isPending() && (invitation.status !== AccountInvitationStatus.Accepted || !invitation.acceptedSubjectId))) {
      return undefined
    }
    const school = await this.repositories.schools.findById(invitation.schoolId)
    if (!school)
      return undefined
    return {
      id: invitation.id,
      kind: invitation.kind,
      channel: invitation.contactChannel,
      value: invitation.contactValue,
      acceptedSubjectId: invitation.acceptedSubjectId,
      expiresAt: invitation.expiresAt.getTime(),
      maskedContact: maskInvitationContact(invitation.contactValue),
      schoolName: school.name,
    }
  }

  async redeemInvitationClaim(id: string, requestId: string, prepare: (contact: Pick<AccountInvitation, 'contactChannel' | 'contactValue' | 'acceptedSubjectId'>, privileged: boolean) => Promise<string | undefined>) {
    const invitation = await this.repositories.accountInvitations.findById(id)
    if (!invitation && this.repositories.administration)
      return redeemAdministrativeClaim(this.administrationDependencies(), id, requestId, prepare)
    if (!invitation || invitation.kind === 'student')
      return undefined
    const actor = createSystemActorMetadata({ schoolId: invitation.schoolId, requestId, systemId: 'account-invitation-public', reason: 'public-invitation-accept' })
    const subjectId = await this.forActor(actor).accountInvitationWorkflow.redeemClaim(invitation, async (current) => {
      const privileged = current.kind === AccountInvitationKind.Staff && await staffInvitationRequiresTotp(this.repositories, current.schoolId, current.targetId)
      return prepare({ contactChannel: current.contactChannel, contactValue: current.contactValue, acceptedSubjectId: current.acceptedSubjectId }, privileged)
    })
    return { subjectId, kind: invitation.kind, schoolId: invitation.schoolId, creationInvitationId: undefined }
  }

  async hasAuthAccountForEmail(email: string): Promise<boolean> {
    const resolver = this.args.authContactResolver
    if (!resolver?.hasAccountForEmail) {
      return false
    }
    return resolver.hasAccountForEmail(email)
  }

  async hasAuthAccountForPhone(phone: string): Promise<boolean> {
    const resolver = this.args.authContactResolver
    if (!resolver?.hasAccountForPhone) {
      return false
    }
    return resolver.hasAccountForPhone(phone)
  }
}
