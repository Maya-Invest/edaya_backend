import { BusinessRuleViolationError, Permission } from '@edaya/core'
import { AdministrationContext, administrationDenied } from './context'
import { externalChannels, updatePlatformSettingsSchema, updateSchoolPreferencesSchema } from './contracts'
import { initialSchoolPolicy } from './policy'

export class SettingsAdministration extends AdministrationContext {
  async preferences(schoolId: string) {
    await this.schoolManager(schoolId)
    const saved = await this.deps.store.get('school', schoolId)
    return { revision: saved?.revision ?? 0, preferences: { notifications: saved?.data.notifications, automaticInvitations: saved?.data.automaticInvitations ?? null, teacherCodes: saved?.data.teacherCodes ?? null }, effective: await this.policy.school(schoolId) }
  }

  async updatePreferences(schoolId: string, raw: unknown) {
    const input = updateSchoolPreferencesSchema.parse(raw)
    return this.execute({ ...input, schoolId }, 'school.preferences.update', { type: 'school', id: schoolId, schoolId }, async () => {
      const school = await this.schoolManager(schoolId)
      if (input.preferences.notifications && (this.actor.kind !== 'staff' || school.ownerSubjectId !== this.actor.subjectId))
        administrationDenied()
    }, async () => {
      const saved = await this.deps.store.get('school', schoolId)
      const choice = input.preferences.notifications
      if (choice) {
        const { allowedChannels } = await this.policy.school(schoolId)
        const previous = saved?.data.notifications
        if (new Set(choice.enabled).size !== choice.enabled.length
          || externalChannels.some(c => !allowedChannels.includes(c) && choice.enabled.includes(c) !== (previous?.enabled.includes(c) ?? true))
          || (choice.preferred ? !choice.enabled.includes(choice.preferred) || (!allowedChannels.includes(choice.preferred) && previous?.preferred !== choice.preferred) : choice.enabled.some(c => allowedChannels.includes(c)))) {
          throw new BusinessRuleViolationError('INVALID_NOTIFICATION_CHANNELS', 'Choose an enabled default and preserve locked channels')
        }
      }
      await this.deps.store.put('school', schoolId, { ...saved?.data ?? initialSchoolPolicy, ...input.preferences }, input.revision, schoolId)
      return this.preferences(schoolId)
    })
  }

  async read() {
    await this.authorize(Permission.PLATFORM_SETTINGS_READ)
    return this.policy.settings()
  }

  async update(raw: unknown) {
    const input = updatePlatformSettingsSchema.parse(raw)
    return this.execute(input, 'platform.settings.update', { type: 'settings', id: 'system', reason: input.reason }, () => this.authorize(Permission.PLATFORM_SETTINGS_MANAGE), async () => {
      const current = await this.policy.settings()
      // The missing consumer must not turn an apparently successful switch into a false security guarantee.
      if (input.settings.sparkEnabled !== current.sparkEnabled || input.settings.sparkDefault !== current.sparkDefault)
        throw new BusinessRuleViolationError('SPARK_ENFORCEMENT_BLOCKED', 'Spark policy changes require the missing Spark application enforcement and qualification')
      const { revision: _revision, initializedAt: _initializedAt, ...existing } = current
      const saved = await this.deps.store.put('settings', 'system', { ...existing, ...input.settings }, input.revision)
      return { ...saved.data, revision: saved.revision, initializedAt: saved.createdAt }
    })
  }
}
