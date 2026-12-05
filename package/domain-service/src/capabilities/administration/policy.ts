import type { AtomicExecutionPort } from '@edaya/core'
import type { EffectiveSchoolPolicy, PlatformSettings, SchoolPolicy } from './contracts'
import type { AdministrationStore } from './ports'
import { BusinessRuleViolationError } from '@edaya/core'
import { externalChannels, platformSettingsSchema, schoolPolicySchema } from './contracts'

const switches = { email: 'notifyEmail', sms: 'notifySms', whatsapp: 'notifyWhatsapp', push: 'notifyPush' } as const
export const initialSchoolPolicy: SchoolPolicy = { active: true, reason: '', organizationId: null, automaticInvitations: null, teacherCodes: null, spark: null }
export function legacyPlatformSettings(input: { profilePhotoMaxBytes?: number, accountInvitationsEnabled?: boolean, teacherCodesEnabled?: boolean }): PlatformSettings {
  const value = platformSettingsSchema.safeParse({
    profilePhotoMaxBytes: input.profilePhotoMaxBytes ?? 1_048_576,
    accountInvitationsEnabled: input.accountInvitationsEnabled !== false,
    automaticInvitationsDefault: true,
    teacherCodesEnabled: input.teacherCodesEnabled !== false,
    teacherCodesDefault: true,
    creationInvitationsEnabled: true,
    accountInvitationTtlDays: 7,
    creationInvitationTtlDays: 7,
    ownershipTransferTtlDays: 7,
    sparkEnabled: true,
    sparkDefault: true,
  })
  if (!value.success)
    throw new BusinessRuleViolationError('ADMIN_SETTINGS_MIGRATION_CONFLICT', 'Deployed settings exceed the supported bounds; resolve the configuration before initialization')
  return value.data
}
export async function initializePlatformSettings(store: AdministrationStore, atomic: AtomicExecutionPort, seed: PlatformSettings | (() => PlatformSettings)) {
  await atomic.execute(async () => {
    if (!await store.get('settings', 'system'))
      await store.put('settings', 'system', platformSettingsSchema.parse(typeof seed === 'function' ? seed() : seed), 0)
  }, { lockKeys: ['administration:settings'] })
}
export class AdministrationPolicy {
  constructor(private readonly store: AdministrationStore) {}
  async settings() {
    const saved = await this.store.get('settings', 'system')
    if (!saved)
      throw new BusinessRuleViolationError('ADMIN_SETTINGS_UNAVAILABLE', 'Platform settings have not been initialized')
    return { notifyEmail: true, notifyPush: true, notifySms: true, notifyWhatsapp: true, ...platformSettingsSchema.parse(saved.data), revision: saved.revision, initializedAt: saved.createdAt }
  }

  async school(schoolId: string): Promise<EffectiveSchoolPolicy> {
    const [system, saved] = await Promise.all([this.settings(), this.store.get('school', schoolId)])
    const school = schoolPolicySchema.parse(saved?.data ?? initialSchoolPolicy)
    const allowedChannels = externalChannels.filter(c => system[switches[c]] !== false)
    return {
      schoolId,
      allowedChannels,
      notifications: school.notifications
        ? {
            enabled: school.notifications.enabled.filter(c => allowedChannels.includes(c)),
            preferred: school.notifications.preferred && allowedChannels.includes(school.notifications.preferred) ? school.notifications.preferred : null,
          }
        : null,
      revision: saved?.revision ?? 0,
      systemRevision: system.revision,
      active: school.active,
      profilePhotoMaxBytes: system.profilePhotoMaxBytes,
      accountInvitationsEnabled: system.accountInvitationsEnabled,
      automaticInvitations: system.accountInvitationsEnabled && (school.automaticInvitations ?? system.automaticInvitationsDefault),
      teacherCodes: system.teacherCodesEnabled && (school.teacherCodes ?? system.teacherCodesDefault),
      accountInvitationTtlDays: system.accountInvitationTtlDays,
      spark: system.sparkEnabled && (school.spark ?? system.sparkDefault),
      sparkEnforcement: 'blocked',
    }
  }

  async assertActive(schoolId: string) {
    const policy = await this.school(schoolId)
    if (!policy.active)
      throw new BusinessRuleViolationError('SCHOOL_SUSPENDED', 'School access is suspended. Account and owner support access remain available.')
    return policy
  }
}
