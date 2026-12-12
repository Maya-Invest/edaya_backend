import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>
function same(actual: any, expected: any) {
  function normalize(row: any) {
    return JSON.parse(
      JSON.stringify(row, (k, v) => {
        if (k === 'createdAt' || k === 'updatedAt') {
          assert.ok(Number.isFinite(Date.parse(v)))
          return 'instant'
        }
        return v
      }),
    )
  }
  assert.deepEqual(normalize(actual), normalize(expected))
}
async function read(set: any, row: any) {
  const filter = { id: row.id }
  same(await set.get(row.id), row)
  same(await set.list(filter), [row])
  same(await set.one(filter), row)
  assert.deepEqual(await set.count(filter), { count: 1 })
}
export async function verifyCommunications(
  staff: Client,
  teacher: Client,
  guardian: Client,
  r: any,
  subjectId: string,
) {
  const c = staff.commands,
    q = staff.queries,
    e = staff.entities
  await assert.rejects(teacher.queries.getSchoolNotificationConfiguration({}), {
    status: 403,
  })
  const original = await q.getSchoolNotificationConfiguration({})
  same(original, r.initial)
  const patch = { ...r.change, expectedUpdatedAt: original.settings.updatedAt }
  await assert.rejects(
    guardian.commands.updateSchoolNotificationConfiguration(patch),
    { status: 403 },
  )
  const saved = await c.updateSchoolNotificationConfiguration(patch)
  same(saved, r.modified)
  const fresh = await q.getSchoolNotificationConfiguration({})
  same(fresh, r.settings)
  assert.equal(fresh.settings.updatedAt, saved.updatedAt)
  await assert.rejects(c.updateSchoolNotificationConfiguration(patch), {
    code: 'NOTIFICATION_TEMPLATE_DOCUMENT_CONFLICT',
  })
  for (const result of [...r.previews, r.invite]) {
    const { event, channel, locale } = result
    assert.deepEqual(
      await q.getNotificationTemplatePreview({ event, channel, locale }),
      result,
    )
  }
  await assert.rejects(
    q.getNotificationTemplatePreview({
      event: 'report_card.published',
      channel: 'email',
      locale: 'fr',
    }),
    { code: 'NOTIFICATION_ADAPTERS_UNAVAILABLE' },
  )
  const profile = await e.staffMembers.get('staff-id')
  const contact = await c.updateNotificationContact({
    notificationEmail: ' staff@example.invalid ',
    notificationPhone: ' 1234567890 ',
  })
  assert.deepEqual(contact, {
    ...profile,
    notificationEmail: 'staff@example.invalid',
    notificationPhone: '1234567890',
  })
  assert.deepEqual(await e.staffMembers.get('staff-id'), contact)
  assert.deepEqual(
    await c.updateNotificationContact({
      notificationEmail: null,
      notificationPhone: null,
    }),
    profile,
  )
  await assert.rejects(guardian.commands.createAnnouncement(r.input), {
    status: 403,
  })
  same(await c.createAnnouncement(r.input), r.draft)
  await read(e.announcements, r.stored)
  await assert.rejects(c.publishAnnouncement(r.publish), {
    code: 'PUBLISH_WITHOUT_TARGETS',
  })
  same(await c.updateAnnouncement(r.edit), r.updated)
  same(await c.addTarget(r.scope), r.audience)
  same(await c.addTarget(r.staff), r.account)
  await read(e.announcementTargets, r.audience)
  const announcementId = r.input.id
  await assert.rejects(c.removeAnnouncement({ announcementId }), {
    code: 'ANNOUNCEMENT_HAS_DEPENDENCIES',
  })
  await assert.rejects(c.archiveAnnouncement({ announcementId }), {
    code: 'ARCHIVE_REQUIRES_PUBLISHED_ANNOUNCEMENT',
  })
  const family = guardian.entities
  assert.deepEqual(await family.announcements.list({ id: announcementId }), [])
  await c.removeAnnouncementTarget({ announcementTargetId: r.staff.id })
  await assert.rejects(teacher.commands.publishAnnouncement(r.publish), {
    status: 403,
  })
  same(await c.publishAnnouncement(r.publish), r.visible)
  same(await c.publishAnnouncement(r.publish), r.visible)
  same(await family.announcements.get(announcementId), r.visible)
  same(await family.announcementTargets.list({ announcementId }), [r.audience])
  assert.deepEqual(
    await teacher.entities.announcements.list({ id: announcementId }),
    [],
  )
  const [delivery] = r.deliveries
  const row = {
    ...delivery,
    subjectId,
    id: delivery.id.replace(
      ':family:',
      ':' + encodeURIComponent(subjectId) + ':',
    ),
  }
  assert.deepEqual(await family.messageDeliveries.list({ announcementId }), [
    row,
  ])
  assert.deepEqual(
    await teacher.entities.messageDeliveries.list({ announcementId }),
    [],
  )
  assert.equal(
    (await guardian.queries.getDeliveryInbox({ limit: 50 })).items.find(
      (v) => v.id === row.id,
    )?.preview,
    row.body,
  )
  await assert.rejects(
    c.removeAnnouncementTarget({ announcementTargetId: r.audience.id }),
    { code: 'ANNOUNCEMENT_TARGET_NOT_DRAFT' },
  )
  same(await c.archiveAnnouncement({ announcementId }), r.archived)
  assert.deepEqual(await family.announcements.list({ id: announcementId }), [])
  assert.deepEqual(await family.messageDeliveries.list({ announcementId }), [
    row,
  ])
  await c.createAnnouncement({ ...r.input, id: 'temporary-notice' })
  await c.removeAnnouncement({ announcementId: 'temporary-notice' })
  assert.deepEqual(await e.announcements.list({ id: 'temporary-notice' }), [])
  console.log(
    'PASS targeted announcements, deduplicated inbox, contacts, locale settings and bilingual notification previews against TypeScript',
  )
}
