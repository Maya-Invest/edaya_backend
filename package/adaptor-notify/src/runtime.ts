import type { EmailTransportPort, NormalizedDeliveryEvent, ResolveInvitationDispatchRecipient, ResolveNotificationDispatchRecipient, SchoolDeliveryAdapters, SmsTransportPort } from '@edaya/core'
import type { NotifyTransportEnv } from './env'
import type { FcmTransport } from './push/fcm'
import type { NotifySql } from './store/types'
import { resolveEmailFrom } from './env'
import { resolveFcmTransport } from './push/fcm'
import { createNotifySqlFromDrizzle } from './store/sql'

/** Enqueue and lookup share the school transaction. Delivery runs after commit. */
export interface NotifyWriter {
  /** All school delivery adapters, for availability and previews (no transport needed). */
  adapters?: SchoolDeliveryAdapters
  invitationEmailEnabled?: boolean
  businessPhones?: SchoolDeliveryAdapters['businessPhone']
  invitationPhones?: SchoolDeliveryAdapters['invitationPhone']
  sql: NotifySql
  sms: Pick<SmsTransportPort, 'implemented'>
}

export interface NotifyRuntime extends NotifyWriter {
  openInvitationToken?: (id: string, envelope: string) => string
  webappOrigin?: string
  adapters?: SchoolDeliveryAdapters
  deliverySql?: NotifySql
  email: EmailTransportPort
  sms: SmsTransportPort
  fcm: FcmTransport
  from: { email: string, name?: string }
  log: (message: string, extra?: Record<string, unknown>) => void
  onDeliveryEvent?: (event: NormalizedDeliveryEvent) => Promise<void>
  maySendSchool?: (schoolId: string, kind: string) => Promise<boolean>
  resolveSchoolRecipient?: ResolveNotificationDispatchRecipient
  resolveInvitationRecipient?: ResolveInvitationDispatchRecipient
}

export interface CreateNotifyRuntimeOptions {
  sql: NotifySql
  openInvitationToken?: (id: string, envelope: string) => string
  webappOrigin?: string
  adapters?: SchoolDeliveryAdapters
  deliverySql?: NotifySql
  env: NotifyTransportEnv
  email: EmailTransportPort
  sms: SmsTransportPort
  log?: (message: string, extra?: Record<string, unknown>) => void
  onDeliveryEvent?: (event: NormalizedDeliveryEvent) => Promise<void>
  maySendSchool?: (schoolId: string, kind: string) => Promise<boolean>
  resolveSchoolRecipient?: ResolveNotificationDispatchRecipient
  resolveInvitationRecipient?: ResolveInvitationDispatchRecipient
  fcm?: FcmTransport
}

export function silentNotifyLog(): (message: string, extra?: Record<string, unknown>) => void {
  return () => {}
}

export function createNotifyRuntime(options: CreateNotifyRuntimeOptions): NotifyRuntime {
  const log = options.log ?? silentNotifyLog()
  return {
    sql: options.sql,
    openInvitationToken: options.openInvitationToken,
    webappOrigin: options.webappOrigin,
    adapters: options.adapters,
    invitationEmailEnabled: options.adapters ? !!options.adapters.invitationEmail : undefined,
    businessPhones: options.adapters?.businessPhone,
    invitationPhones: options.adapters?.invitationPhone,
    deliverySql: options.deliverySql ?? options.sql,
    email: options.email,
    sms: options.sms,
    fcm: options.fcm ?? resolveFcmTransport(options.env.FCM_SERVICE_ACCOUNT_JSON, log),
    from: resolveEmailFrom(options.env),
    log,
    onDeliveryEvent: options.onDeliveryEvent,
    maySendSchool: options.maySendSchool,
    resolveSchoolRecipient: options.resolveSchoolRecipient,
    resolveInvitationRecipient: options.resolveInvitationRecipient,
  }
}

export function createNotifyRuntimeFromDrizzle(options: {
  db: unknown
  openInvitationToken?: (id: string, envelope: string) => string
  webappOrigin?: string
  adapters?: SchoolDeliveryAdapters
  getExecutor?: () => unknown
  env: NotifyTransportEnv
  email: EmailTransportPort
  sms: SmsTransportPort
  log?: CreateNotifyRuntimeOptions['log']
  onDeliveryEvent?: CreateNotifyRuntimeOptions['onDeliveryEvent']
  maySendSchool?: (schoolId: string, kind: string) => Promise<boolean>
  resolveSchoolRecipient?: ResolveNotificationDispatchRecipient
  resolveInvitationRecipient?: ResolveInvitationDispatchRecipient
  fcm?: FcmTransport
}): NotifyRuntime {
  return createNotifyRuntime({
    sql: createNotifySqlFromDrizzle(options.db, options.getExecutor),
    deliverySql: createNotifySqlFromDrizzle(options.db),
    env: options.env,
    openInvitationToken: options.openInvitationToken,
    webappOrigin: options.webappOrigin,
    adapters: options.adapters,
    email: options.email,
    sms: options.sms,
    log: options.log,
    onDeliveryEvent: options.onDeliveryEvent,
    maySendSchool: options.maySendSchool,
    resolveSchoolRecipient: options.resolveSchoolRecipient,
    resolveInvitationRecipient: options.resolveInvitationRecipient,
    fcm: options.fcm,
  })
}
