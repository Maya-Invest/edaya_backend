import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { EVENT_NOTIFICATION_TEMPLATE_KEYS, NOTIFICATION_TEMPLATE_SQL_COLUMNS } from '@edaya/core'
import { invitationTemplate, schoolEventTemplate } from '@edaya/notification-templates'
import { PGlite } from '@electric-sql/pglite'
import { expect, test } from 'bun:test'
import { drizzle } from 'drizzle-orm/pglite'
import { PostgresSchoolNotificationTemplatesStore } from '../../src/stores/school-notification-templates-store'
import { migrationDirectory } from '../support/authorization-database'

function storedDefaultEntry(key: typeof EVENT_NOTIFICATION_TEMPLATE_KEYS[number], flags: Record<string, boolean>) {
  const template = schoolEventTemplate(key, 'en')
  // Pre-0076 family-feedback rows had plain `<p>${body}</p>` before link-rich email HTML was added.
  const richBody = key === 'family_feedback.opened' || key === 'family_feedback.reminder'
    ? `<p>${template.body}</p>`
    : template.emailHtml
  return {
    ...flags,
    base_message: { title: template.title, body: template.body },
    rich_message: { subject: template.emailSubject, body: richBody },
    simple_message: { body: template.smsBody },
  }
}

test('platform notification copy cutover archives school copy, flags customizations and keeps channel switches', async () => {
  const db = new PGlite()
  const cutover = '0076_platform_notification_copy.sql'
  const migrate = (name: string) => db.exec(readFileSync(join(migrationDirectory, name), 'utf8'))
  const defaultFlags = { enable_email: true, enable_push: true, enable_sms: false }
  const invitation = invitationTemplate('en')
  const storedInvitation = { rich_message: { subject: invitation.emailSubject, body: invitation.emailHtml }, simple_message: { body: invitation.smsBody } }

  try {
    for (const file of readdirSync(migrationDirectory).filter(name => name.endsWith('.sql') && name < cutover).sort())
      await migrate(file)

    await db.exec(`INSERT INTO schools (id, name, short_name, time_zone, created_at) VALUES
      ('sch-default', 'Default', 'DEF', 'UTC', now()), ('sch-custom', 'Custom', 'CUS', 'UTC', now())`)
    const insert = async (schoolId: string, entries: Record<string, unknown>, account: unknown, invitationSms: boolean) => {
      const columns = Object.keys(entries)
      await db.query(
        `INSERT INTO school_notification_templates (school_id, invitation_sms_enabled, account_invitation, created_at, updated_at, ${columns.join(', ')})
         VALUES ($1, $2, $3::jsonb, now(), now(), ${columns.map((_, index) => `$${index + 4}::jsonb`).join(', ')})`,
        [schoolId, invitationSms, JSON.stringify(account), ...columns.map(column => JSON.stringify(entries[column]))],
      )
    }

    // Platform defaults everywhere; SMS switched on for attendance.
    await insert('sch-default', Object.fromEntries(EVENT_NOTIFICATION_TEMPLATE_KEYS.map(key => [
      NOTIFICATION_TEMPLATE_SQL_COLUMNS[key],
      storedDefaultEntry(key, key === 'attendance.recorded' ? { ...defaultFlags, enable_sms: true } : defaultFlags),
    ])), storedInvitation, true)

    // Custom report-card wording with email disabled, custom invitation, family feedback columns missing.
    const required = EVENT_NOTIFICATION_TEMPLATE_KEYS.filter(key => !key.startsWith('family_feedback.'))
    await insert('sch-custom', Object.fromEntries(required.map(key => [
      NOTIFICATION_TEMPLATE_SQL_COLUMNS[key],
      key === 'report_card.published'
        ? { ...storedDefaultEntry(key, { ...defaultFlags, enable_email: false }), base_message: { title: 'Bulletin disponible', body: '{{studentName}}' } }
        : storedDefaultEntry(key, defaultFlags),
    ])), { ...storedInvitation, simple_message: { body: 'Bienvenue {{inviteeName}}' } }, false)

    await migrate(cutover)

    const archive = (await db.query<{ school_id: string, template_key: string, customized: boolean }>(
      'SELECT school_id, template_key, customized FROM school_notification_copy_archive ORDER BY school_id, template_key',
    )).rows
    expect(archive.filter(row => row.school_id === 'sch-default')).toHaveLength(EVENT_NOTIFICATION_TEMPLATE_KEYS.length + 1)
    expect(archive.filter(row => row.customized)).toEqual([
      { school_id: 'sch-custom', template_key: 'account_invitation', customized: true },
      { school_id: 'sch-custom', template_key: 'report_card.published', customized: true },
    ])
    expect(archive.filter(row => row.school_id === 'sch-custom')).toHaveLength(required.length + 1)

    const rows = (await db.query<Record<string, unknown> & { default_locale: string, account_invitation: unknown }>('SELECT * FROM school_notification_templates ORDER BY school_id')).rows
    for (const row of rows) {
      expect(row.default_locale).toBe('fr')
      expect(row.account_invitation).toEqual({})
      for (const key of EVENT_NOTIFICATION_TEMPLATE_KEYS)
        expect(Object.keys(row[NOTIFICATION_TEMPLATE_SQL_COLUMNS[key]] as object).sort()).toEqual(['enable_email', 'enable_push', 'enable_sms'])
    }

    const store = new PostgresSchoolNotificationTemplatesStore(drizzle(db))
    const defaults = await store.findById('sch-default')
    expect(defaults?.attendanceRecorded).toEqual({ ...defaultFlags, enable_sms: true })
    expect(defaults?.invitationSmsEnabled).toBe(true)
    const custom = await store.findById('sch-custom')
    expect(custom?.reportCardPublished).toEqual({ ...defaultFlags, enable_email: false })
    // Missing event entries get the current delivery defaults.
    expect(custom?.familyFeedbackOpened).toEqual(defaultFlags)
    expect(custom?.defaultLocale).toBe('fr')
  }
  finally { await db.close() }
}, 60000)
