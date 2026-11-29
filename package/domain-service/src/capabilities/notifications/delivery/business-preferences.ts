import type { AuthContact, BusinessPreferences, BusinessProfileScope, PhoneMethod } from '@edaya/core'
import type { BaseSchoolService } from '../../../services/base-school-service'
import type { BusinessPreferencesWorkflowRepositories } from '../../../services/runtime/workflow-repository-catalog'
import { createHash, randomInt, randomUUID } from 'node:crypto'
import { denyResourceAccess } from '@edaya/authorization'
import { BusinessRuleViolationError } from '@edaya/core'
import { pickWorkflowRepositories } from '../../../services/runtime/workflow-repository-catalog'

export const initialBusinessPreferences: BusinessPreferences = {
  emailSource: 'use_sign_in',
  phoneSource: 'use_sign_in',
  customEmail: null,
  customPhone: null,
  emailEnabled: true,
  phoneEnabled: false,
  pushEnabled: false,
  phoneMethod: 'school_default',
}
export function effectiveBusinessContacts(settings: BusinessPreferences, signIn?: AuthContact) {
  return { email: settings.emailSource === 'custom' ? settings.customEmail ?? undefined : signIn?.email, phone: settings.phoneSource === 'custom' ? settings.customPhone ?? undefined : signIn?.phone }
}
export class BusinessPreferenceWorkflow {
  private readonly repositories: BusinessPreferencesWorkflowRepositories

  constructor(private readonly base: BaseSchoolService) {
    this.repositories = pickWorkflowRepositories('businessPreferences', base.repositories)
  }

  private async scope(): Promise<BusinessProfileScope> {
    const actor = this.base.actor
    if (actor.kind !== 'teacher' && actor.kind !== 'guardian')
      return denyResourceAccess()
    const teacher = actor.kind === 'teacher'
    const id = teacher ? actor.teacherId : actor.guardianId
    const active = teacher ? await this.repositories.teachers.findById(id) : await this.repositories.guardians.findById(id)
    if (!active || active.schoolId !== actor.schoolId || active.subjectId !== actor.subjectId
      || ('isActive' in active ? !active.isActive : !active.hasAccess)) {
      return denyResourceAccess()
    }
    return { schoolId: actor.schoolId, subjectId: actor.subjectId, kind: actor.kind, profileId: id }
  }

  private get store() {
    const store = this.repositories.businessPreferences
    if (!store)
      throw new BusinessRuleViolationError('preferences_unavailable', 'Messaging settings unavailable')
    return store
  }

  async read() {
    const scope = await this.scope()
    const preferences = await this.store.get(scope) ?? initialBusinessPreferences
    const primary = await this.base.authContactResolver?.resolveBySubjectId(scope.subjectId)
    const policy = (await this.base.templateService.resolveTemplateDocument(scope.schoolId)).phonePolicy?.business
    const allowed: PhoneMethod[] = policy?.allowed ?? ['sms']
    const contact = effectiveBusinessContacts(preferences, primary)
    const enabled = this.base.notificationGateway.phoneMethods?.(contact.phone) ?? []
    return { ...preferences, primaryEmail: primary?.email ?? null, primaryPhone: primary?.phone ?? null, methods: allowed.filter(method => enabled.includes(method)), defaultMethod: policy?.default ?? (policy ? null : 'sms' as const) }
  }

  async update(patch: Partial<Omit<BusinessPreferences, 'customEmail' | 'customPhone'>>) {
    const scope = await this.scope()
    await this.base.atomicExecution.execute(async () => {
      const current = await this.read()
      for (const kind of ['email', 'phone'] as const) {
        const source = kind === 'email' ? patch.emailSource : patch.phoneSource
        const primary = kind === 'email' ? current.primaryEmail : current.primaryPhone
        const custom = kind === 'email' ? current.customEmail : current.customPhone
        if (source === 'use_sign_in' && !primary)
          throw new BusinessRuleViolationError('messaging_primary_required', 'Select a verified sign-in contact')
        if (source === 'custom' && !custom)
          throw new BusinessRuleViolationError('verification_required', 'Verify the custom contact first')
      }
      if (patch.phoneMethod && patch.phoneMethod !== 'school_default' && !current.methods.includes(patch.phoneMethod))
        throw new BusinessRuleViolationError('method_unavailable', 'Selected phone method unavailable')
      await this.store.save(scope, { ...(await this.store.get(scope) ?? initialBusinessPreferences), ...patch }, patch)
    }, { lockKeys: [this.lock(scope)] })
    return this.read()
  }

  private lock(scope: BusinessProfileScope) { return `messaging-profile:${JSON.stringify(scope)}` }
  async start(kind: 'email' | 'phone', raw: string, send: (value: string, code: string, id: string) => Promise<void>) {
    const scope = await this.scope()
    const value = kind === 'email' ? raw.trim().toLowerCase() : raw.trim().replace(/[ ().-]/g, '')
    if (kind === 'email' ? !/^[^\s@]+@[^\s@][^\s.@]*\.[^\s@]+$/.test(value) : !/^\+[1-9]\d{6,14}$/.test(value))
      throw new BusinessRuleViolationError('invalid_contact', 'Invalid delivery address')
    const id = randomUUID()
    const code = String(randomInt(1000000)).padStart(6, '0')
    const digest = createHash('sha256').update(`${id}:${code}`).digest('hex')
    const reserved = await this.base.atomicExecution.execute(() => this.store.reserve(scope, kind, value, id, digest), { lockKeys: [this.lock(scope), `contact-account:${scope.subjectId}`, `contact-destination:${value}`] })
    if (!reserved)
      throw new BusinessRuleViolationError('rate_limited', 'Please wait before requesting another code')
    await send(value, code, id)
    return { challenge: id }
  }

  async confirm(id: string, code: string) {
    const scope = await this.scope()
    const digest = createHash('sha256').update(`${id}:${code}`).digest('hex')
    const verified = await this.base.atomicExecution.execute(async () => {
      const result = await this.store.confirm(scope, id, digest)
      if (!result)
        return false
      const prefs = await this.store.get(scope) ?? initialBusinessPreferences
      const change = result.kind === 'email' ? { emailSource: 'custom' as const, customEmail: result.value } : { phoneSource: 'custom' as const, customPhone: result.value }
      await this.store.save(scope, { ...prefs, ...change }, change)
      return true
    }, { lockKeys: [this.lock(scope)] })
    if (!verified)
      throw new BusinessRuleViolationError('invalid_code', 'Verification code invalid or expired')
    return this.read()
  }
}
