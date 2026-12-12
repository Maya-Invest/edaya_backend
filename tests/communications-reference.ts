import { EVENT_NOTIFICATION_TEMPLATE_KEYS } from '../../edaya_backend/package/notification-templates/src/keys'
import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import { seedSchoolNotificationTemplates } from '../../edaya_backend/package/domain-service/src/capabilities/notifications/templates/seed-school-notification-templates'
import { AnnouncementTargetKind } from '../../edaya_backend/package/domain-core/src/index'
type Fixture = Awaited<ReturnType<typeof createCurriculumTestApp>>
export async function communicationsReference({
  app,
  schoolRepositories: db,
}: Fixture) {
  const c = app.communicationsWorkflow,
    schoolId = 'eden'
  await seedSchoolNotificationTemplates(db, schoolId)
  const initial = await app.getSchoolNotificationConfiguration()
  const change = {
    schoolId,
    defaultLocale: 'en' as const,
    events: {
      'attendance.recorded': { email: false, push: false, phone: true },
      'announcement.published': { push: false },
    },
  }
  const modified = (
    await app.notificationTemplatesWorkflow.updateSchoolNotificationConfiguration(
      change,
    )
  ).data
  const settings = await app.getSchoolNotificationConfiguration()
  const previews = []
  for (const event of EVENT_NOTIFICATION_TEMPLATE_KEYS) {
    for (const locale of ['fr', 'en'] as const)
      previews.push(
        await app.getNotificationTemplatePreview({
          channel: 'inbox',
          event,
          locale,
        }),
      )
  }
  const invite = await app.getNotificationTemplatePreview({
    channel: 'push',
    event: 'account_invitation',
    locale: 'fr',
  })
  const input = {
    id: 'notice-class',
    schoolId,
    title: 'Activities',
    content: 'Dear families',
    createdBy: 'staff-id',
  }
  const draft = (await c.createAnnouncement(input)).data
  const announcementId = draft.id
  const stored = (await db.announcements.findById(announcementId))!.data
  const edit = {
    announcementId,
    title: 'Museum trip',
    content: 'Departure at 9 am.',
    priority: 'important' as any,
    expiresAt: new Date('2028-10-23T00:00:00Z'),
  }
  const updated = (await c.updateAnnouncement(edit)).data
  const scope = {
    id: 'trip-guardian',
    announcementId,
    targetKind: AnnouncementTargetKind.Guardian,
    targetId: 'guardian-id',
  }
  const audience = (await c.addTarget(scope)).data
  const staff = {
    id: 'trip-staff',
    announcementId,
    targetKind: AnnouncementTargetKind.StaffMember,
    targetId: 'staff-id',
  }
  const account = (await c.addTarget(staff)).data
  await c.removeAnnouncementTarget({ announcementTargetId: staff.id })
  const publish = {
    announcementId,
    publishedAt: new Date('2026-11-23T10:00:00Z'),
  }
  const visible = (await c.publishAnnouncement(publish)).data
  const deliveries = (await db.messageDeliveries.list({ announcementId })).map(
    (row) => row.data,
  )
  const archived = (await c.archiveAnnouncement({ announcementId })).data
  await c.createAnnouncement({ ...input, id: 'temporary-notice' })
  await c.removeAnnouncement({ announcementId: 'temporary-notice' })
  return {
    initial,
    change,
    modified,
    settings,
    previews,
    invite,
    input,
    draft,
    stored,
    edit,
    updated,
    scope,
    audience,
    staff,
    account,
    publish,
    visible,
    deliveries,
    archived,
  }
}
