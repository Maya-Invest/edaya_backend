import type { SchoolNotificationTemplatesData } from '@edaya/core'
import { MINIMAL_AUTH_FIXTURE_STAFF_EMAIL } from '@edaya/fixtures/meta/dev-auth-fixtures'
import { SEED_SCHOOL_ID } from '@edaya/fixtures/shared/ids'
import { expect, it } from 'bun:test'
import { seedSchoolNotificationTemplates } from '../../../../package/domain-service/src/capabilities/notifications/templates/seed-school-notification-templates'
import { createInProcessSchoolClient } from '../support/in-process-school-client'
import { describeWithMinimalSchool } from '../support/minimal-route-test-context'

describeWithMinimalSchool('school notification settings HTTP', (getContext) => {
  it('updates only language and channel switches; school wording commands are refused', async () => {
    const { application, app, authHeaders } = getContext()
    const authorization = (await authHeaders(MINIMAL_AUTH_FIXTURE_STAFF_EMAIL)).authorization
    const client = createInProcessSchoolClient(app, { headers: { authorization } })

    await seedSchoolNotificationTemplates(application.repositories, SEED_SCHOOL_ID)
    const before = await client.entities.schoolNotificationTemplates.get(SEED_SCHOOL_ID) as SchoolNotificationTemplatesData

    expect(before).toMatchObject({ schoolId: SEED_SCHOOL_ID, invitationSmsEnabled: false })
    // The stored document holds switches only: wording belongs to the EDaya catalog.
    expect(Object.keys(before.incidentRecorded).sort()).toEqual(['enable_email', 'enable_push', 'enable_sms'])

    const updated = await client.commands.updateSchoolNotificationConfiguration({
      schoolId: SEED_SCHOOL_ID,
      invitationSmsEnabled: true,
      events: { 'incident.recorded': { email: false, push: true, phone: true } },
    }) as SchoolNotificationTemplatesData

    expect(updated.invitationSmsEnabled).toBe(true)
    expect(updated.incidentRecorded).toEqual({ enable_email: false, enable_push: true, enable_sms: true })
    expect(updated.announcementPublished).toEqual(before.announcementPublished)

    const fetched = await client.entities.schoolNotificationTemplates.get(SEED_SCHOOL_ID) as SchoolNotificationTemplatesData
    expect(fetched.invitationSmsEnabled).toBe(true)
    expect(fetched.incidentRecorded).toEqual({ enable_email: false, enable_push: true, enable_sms: true })

    await expect(client.commands.updateSchoolNotificationTemplates({
      schoolId: SEED_SCHOOL_ID,
      templates: { 'incident.recorded': { base_message: { title: 'Custom', body: 'Custom' } } },
    })).rejects.toBeDefined()
    await expect(client.commands.resetSchoolNotificationTemplates({
      schoolId: SEED_SCHOOL_ID,
      templateKey: 'incident.recorded',
    })).rejects.toBeDefined()

    const after = await client.entities.schoolNotificationTemplates.get(SEED_SCHOOL_ID) as SchoolNotificationTemplatesData
    expect(after.incidentRecorded).toEqual(fetched.incidentRecorded)
  })
})
