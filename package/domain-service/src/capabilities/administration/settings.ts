import { BusinessRuleViolationError, Permission } from '@edaya/core'
import { AdministrationContext } from './context'
import { updatePlatformSettingsSchema, updateSchoolPreferencesSchema } from './contracts'
import { initialSchoolPolicy } from './policy'

export class SettingsAdministration extends AdministrationContext {
  async preferences(schoolId: string) {
    await this.schoolManager(schoolId)
    const saved = await this.deps.store.get('school', schoolId)
    return { revision: saved?.revision ?? 0, preferences: { automaticInvitations: saved?.data.automaticInvitations ?? null, teacherCodes: saved?.data.teacherCodes ?? null }, effective: await this.policy.school(schoolId) }
  }

  async updatePreferences(schoolId: string, raw: unknown) {
    const input = updateSchoolPreferencesSchema.parse(raw)
    return this.execute({ ...input, schoolId }, 'school.preferences.update', { type: 'school', id: schoolId, schoolId }, () => this.schoolManager(schoolId), async () => {
      const saved = await this.deps.store.get('school', schoolId)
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
      const saved = await this.deps.store.put('settings', 'system', input.settings, input.revision)
      return { ...saved.data, revision: saved.revision, initializedAt: saved.createdAt }
    })
  }
}
