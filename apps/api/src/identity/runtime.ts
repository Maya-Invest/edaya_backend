import type { OtpDeliveryPort, PrivilegedAccountPolicyPort } from '@edaya/account'
import type { SmsRouterPort } from '@edaya/adaptor-sms'
import type { Environment } from './env'
import type { IdentitySigningKeys } from './jwt-keys'
import { createHash } from 'node:crypto'
import { AccountService, NotificationLanguageService } from '@edaya/account'
import { accountAdministration, createAccountRepository, createAccountSecurity, notificationLanguages, teacherQuickCodes } from '@edaya/adaptor-account'
import { createBetterAuthAdapter } from '@edaya/adaptor-auth-better-auth'
import { sql } from 'drizzle-orm'
import { methodEnabled } from '@/lib/sms-config'
import { resolveSmsRouter } from '@/runtime/shared/adapters/sms-router'
import { createAccountAuthHandler } from './account-auth'
import { createAuthDatabase } from './database'
import { ensureIdentitySigningKeys } from './jwt-keys'
import { createOtpDelivery } from './otp-delivery'
import { phoneMethods } from './phone-config'
import { quickCodeDelivery } from './quick-code-delivery'
import { createTermsPolicy } from './terms-policy'

export interface IdentityRuntime {
  env: Environment
  db: unknown
  keys: IdentitySigningKeys
  accounts: AccountService
  sendContactCode: (kind: 'email' | 'phone', destination: string, code: string, attemptId: string, locale: 'en' | 'fr') => Promise<void>
  quickCodeDelivery: ReturnType<typeof quickCodeDelivery>
  quickCodes: ReturnType<typeof teacherQuickCodes>
  notificationLanguage: NotificationLanguageService
  administration: ReturnType<typeof accountAdministration>
  accountById: ReturnType<typeof createAccountRepository>['repository']['get']
  auth: {
    handler: (request: Request) => Promise<Response>
    purgeExpiredCredentials: () => Promise<void>
  }
  close: () => Promise<void>
}
export interface CreateIdentityRuntimeOptions {
  schoolReceipt?: (receipt: import('@edaya/account').DeliveryReceipt) => Promise<void>
  /** Stores Meta template review changes received on the WhatsApp webhook. */
  whatsappTemplateStatus?: (update: import('./whatsapp-webhook').WhatsAppTemplateStatusUpdate) => Promise<void>
  /** Copies account notification language changes to School. */
  notificationLanguageSync?: import('@edaya/account').NotificationLanguageSyncPort
  keys?: IdentitySigningKeys
  teacherCodesAvailable?: () => Promise<boolean>
  teacherEligible?: (scope: { teacherId: string, schoolId: string }, accountId: string) => Promise<boolean>
  /** Explicit local capture composition only; never inferred for Workers. */
  localFixtures?: boolean
  /** Integration tests capture delivery here while retaining the real provider. */
  delivery?: OtpDeliveryPort
  smsRouter?: SmsRouterPort
  /** Account expiration tests can advance time without waiting in real time. */
  now?: () => number
  /** Test composition can enforce policy for isolated fixture accounts. */
  privilegedPolicy?: PrivilegedAccountPolicyPort
}
const attached = new WeakMap<object, IdentityRuntime | Promise<IdentityRuntime>>()
export function attachIdentityRuntime(env: object, runtime: IdentityRuntime): void {
  attached.set(env, runtime)
}
export function attachedIdentityRuntime(env: object) {
  return attached.get(env)
}
export async function resolveIdentityRuntime(env: Environment): Promise<IdentityRuntime> {
  const existing = attached.get(env)
  if (existing) {
    return existing
  }
  const created = createIdentityRuntime(env)
  attached.set(env, created)
  const runtime = await created
  attached.set(env, runtime)
  return runtime
}
export async function createIdentityRuntime(env: Environment, options: CreateIdentityRuntimeOptions = {}): Promise<IdentityRuntime> {
  const handle = await createAuthDatabase(env)
  try {
    const keys = options.keys ?? await ensureIdentitySigningKeys(handle.db)
    const { repository, db } = createAccountRepository(handle.db, options.now)
    if (env.NODE_ENV === 'production' && !env.ACCOUNT_SECURITY_KEYS)
      throw new Error('ACCOUNT_SECURITY_KEYS is required in production')
    const keyring = env.ACCOUNT_SECURITY_KEYS
      ? JSON.parse(env.ACCOUNT_SECURITY_KEYS) as Record<string, string>
      : { v1: createHash('sha256').update(`local-account-key:${env.BETTER_AUTH_SECRET}`).digest('base64') }
    const security = createAccountSecurity(keyring, env.ACCOUNT_SECURITY_KEY_VERSION)
    const smsRouter = options.smsRouter ?? resolveSmsRouter(env)
    const delivery = options.delivery ?? createOtpDelivery(env, fetch, smsRouter)
    const provider = createBetterAuthAdapter(db, { secret: env.BETTER_AUTH_SECRET, baseUrl: env.BETTER_AUTH_URL, generation: env.AUTH_PROVIDER_GENERATION, delivery })
    const quickCodes = teacherQuickCodes(db, env.BETTER_AUTH_SECRET)
    const accounts = new AccountService(repository, provider, security, options.privilegedPolicy ?? { async requiresTotp(_accountId) {
      if (!env.REQUIRE_PRIVILEGED_TOTP)
        return false
      throw new Error('Privileged Account policy must be composed in-process')
    } }, options.now ?? Date.now, env.RUNTIME !== 'worker' && env.NODE_ENV !== 'production' && (env.NODE_ENV === 'test' || options.localFixtures === true), { mode: env.PHONE_AUTH_MODE, supports: phone => /^\+225(?:01|05|07)\d{8}$/.test(phone) && (env.PHONE_AUTH_MODE === 'whatsapp_first' || smsRouter.supports(phone)), methods: phone => phoneMethods(env).channels.filter(method => method !== 'sms' || smsRouter.supports(phone)), delivery }, createTermsPolicy(env), async () => ({ eligible: env.ALLOW_PUBLIC_ACCOUNT_REGISTRATION === true }), { lookup: quickCodes.lookup, eligible: options.teacherEligible ?? (async () => false) }, methodEnabled(env, 'otp', 'email'))
    const notificationLanguage = new NotificationLanguageService(accounts, notificationLanguages(db), options.notificationLanguageSync, options.now ?? Date.now)
    const auth = {
      handler: createAccountAuthHandler(accounts, env, keys, options.schoolReceipt, notificationLanguage, options.whatsappTemplateStatus, options.teacherCodesAvailable),
      async purgeExpiredCredentials() {
        const now = (options.now ?? Date.now)()
        for (const table of ['session', 'pending', 'invitation_redemption', 'quota', 'otp_cooldown', 'otp_request', 'otp_receipt'])
          await db.execute(sql`DELETE FROM ${sql.identifier('identity')}.${sql.identifier(table)} WHERE expires_at<=${now}`)
        await db.execute(sql`DELETE FROM identity.challenge WHERE expires_at<=${now - 3600000}`)
        // Hourly retry for language changes School has not acknowledged.
        await notificationLanguage.retryUnsynced()
      },
    }
    return {
      env,
      db: handle.db,
      keys,
      auth,
      accounts,
      quickCodes,
      notificationLanguage,
      async sendContactCode(kind, destination, code, attemptId, locale) {
        const channel = kind === 'email' ? 'email' : phoneMethods(env).channels.find(method => method !== 'sms' || smsRouter.supports(destination))
        if (!channel)
          throw new Error('Contact verification unavailable')
        const result = await delivery.send({ destination, channel, code, attemptId, locale })
        if (result && result.status === 'failed')
          throw new Error('Contact verification unavailable')
      },
      quickCodeDelivery: quickCodeDelivery(env, smsRouter),
      administration: accountAdministration(db),
      accountById: repository.get,
      close: () => handle.dispose(),
    }
  }
  catch (error) {
    await handle.dispose()
    throw error
  }
}
