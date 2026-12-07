import type { ActorMetadata } from '@edaya/authorization'
import type { AtomicExecutionPort, DurableWorkPort, FileStoragePort } from '@edaya/core'
import type { CommandExecution, SchoolRepositories, SchoolService } from '@edaya/service'
import { SchoolApplication as CoreSchoolApplication } from '@edaya/service'

type CoreSchoolApplicationArgs = ConstructorParameters<typeof CoreSchoolApplication>[0]

export class ApiSchoolApplication {
  private readonly application: CoreSchoolApplication

  constructor(args: CoreSchoolApplicationArgs) {
    this.application = new CoreSchoolApplication(args)
  }

  drainAdministrationMail(mail: import('@edaya/service').AdministrationMailPort) { return this.application.drainAdministrationMail(mail) }

  get administrationPolicy() { return this.application.administrationPolicy }
  administration(...args: Parameters<CoreSchoolApplication['administration']>) { return this.application.administration(...args) }

  accountRequiresPrivilegedTotp(accountId: string) {
    return this.application.accountRequiresPrivilegedTotp(accountId)
  }

  reviewInvitationClaim(...args: Parameters<CoreSchoolApplication['reviewInvitationClaim']>) {
    return this.application.reviewInvitationClaim(...args)
  }

  redeemInvitationClaim(...args: Parameters<CoreSchoolApplication['redeemInvitationClaim']>) {
    return this.application.redeemInvitationClaim(...args)
  }

  /** Stores Identity's account notification language for School deliveries; stale versions are ignored. */
  async setAccountNotificationLocale(subjectId: string, locale: 'fr' | 'en' | null, version: number): Promise<void> {
    const store = this.application.repositories.accountNotificationLocales
    if (!store)
      throw new Error('Account notification locale store is not configured')
    await store.set(subjectId, locale, version)
  }

  deliveryTrend(...args: Parameters<CoreSchoolApplication['deliveryTrend']>) {
    return this.application.deliveryTrend(...args)
  }

  listPlatformNotificationDeliveries(...args: Parameters<CoreSchoolApplication['listPlatformNotificationDeliveries']>) {
    return this.application.listPlatformNotificationDeliveries(...args)
  }

  getPlatformNotificationDeliveryInspection(...args: Parameters<CoreSchoolApplication['getPlatformNotificationDeliveryInspection']>) {
    return this.application.getPlatformNotificationDeliveryInspection(...args)
  }

  get importPersistence(): import('@edaya/core').ImportPersistencePort {
    return this.application.importPersistence
  }

  get repositories(): SchoolRepositories {
    return this.application.repositories
  }

  get atomicExecution(): AtomicExecutionPort {
    return this.application.atomicExecution
  }

  get commandExecution(): CommandExecution {
    return this.application.commandExecution
  }

  get durableWork(): DurableWorkPort {
    return this.application.durableWork
  }

  get fileStorage(): FileStoragePort {
    return this.application.fileStorage
  }

  forActor(actor: ActorMetadata): SchoolService {
    return this.application.forActor(actor)
  }

  hasAuthAccountForEmail(email: string): Promise<boolean> {
    return this.application.hasAuthAccountForEmail(email)
  }

  hasAuthAccountForPhone(phone: string): Promise<boolean> {
    return this.application.hasAuthAccountForPhone(phone)
  }
}
