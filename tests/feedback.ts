import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>

function comparable(obj: any) {
  return JSON.parse(
    JSON.stringify(obj, (key, v) => {
      if (
        typeof v === 'string' &&
        /^(?:created|updated|completed|opened|closed|archived|published|cancelled)At$/.test(
          key,
        )
      ) {
        assert.ok(Number.isFinite(Date.parse(v)), v)
        return 'time'
      }
      return v
    }),
  )
}
function same(actual: any, expected: any) {
  assert.deepEqual(comparable(actual), comparable(expected))
}
export async function verifyFeedback(
  staff: Client,
  teacher: Client,
  guardian: Client,
  studentId: string,
  expected: any,
  respond: () => Promise<void>,
  read: () => Promise<void>,
) {
  const r = JSON.parse(
    JSON.stringify(expected)
      .replaceAll('s1', studentId)
      .replaceAll('Ben Test', studentId === 's2' ? 'Ann Test' : 'Ben Test'),
  )
  const q = staff.queries,
    c = staff.commands,
    h = guardian.queries,
    t = teacher.queries
  const { id } = r.input,
    year = { academicYearId: 'y1' },
    targetId = r.slot.targetId,
    target = { campaignId: id, targetId }
  same(await c.createFamilyFeedbackTemplate(r.form), r.created)
  same(await c.updateFamilyFeedbackTemplate(r.change), r.enabled)
  same(await c.createFamilyFeedbackTemplate(r.form), r.enabled)
  same(await q.listFamilyFeedbackTemplates({}), r.templates)
  same(await q.getFamilyFeedbackTemplate({ id: r.form.id }), r.enabled)
  same(await c.createFamilyFeedbackCampaign(r.input), r.draft)
  await assert.rejects(
    c.archiveFamilyFeedbackTemplate({ id: r.form.id, requestId: 'used' }),
    { code: 'FAMILY_FEEDBACK_TEMPLATE_IN_USE' },
  )
  same(await c.updateFamilyFeedbackCampaign(r.edit), r.dates)
  same(await q.previewFamilyFeedbackAudience({ campaignId: id }), r.preview)
  same(
    await c.scheduleFamilyFeedbackCampaign({ id, requestId: 'schedule' }),
    r.scheduled,
  )
  same(await c.openFamilyFeedbackCampaign({ id, requestId: 'open' }), r.open)
  same(await q.getFamilyFeedbackCampaign({ id }), r.detail)
  same(await q.getStaffFeedbackCampaigns({ ...year, campaignId: id }), {
    items: r.list,
  })
  same(await q.listFamilyFeedbackCampaigns(year), r.list)
  same(await q.getStaffFeedbackOptions(year), r.options)
  same(
    await q.getStaffFeedbackTeacherTargets({
      ...year,
      teacherId: 'teacher-id',
    }),
    { items: r.targets },
  )
  same(await h.listGuardianFamilyFeedbackCampaigns({ studentId }), r.available)
  same(await h.getGuardianFeedbackCampaigns({ studentId }), {
    items: r.available,
  })
  await assert.rejects(h.getGuardianFeedbackCampaigns({ studentId: 's3' }), {
    status: 403,
  })
  for (const locale of ['en', 'fr'])
    same(
      await h.getGuardianFamilyFeedbackQuestionnaire({ ...r.slot, locale }),
      r[locale],
    )
  await assert.rejects(
    guardian.commands.submitFamilyFeedbackResponse({
      ...r.answer,
      answers: { pace: 1 },
    }),
    { code: 'FAMILY_FEEDBACK_ANSWER_INVALID' },
  )
  await respond()
  same(
    await guardian.commands.submitFamilyFeedbackResponse(r.answer),
    r.receipt,
  )
  same(
    await guardian.commands.submitFamilyFeedbackResponse({
      ...r.answer,
      requestId: 'retry',
    }),
    { ...r.receipt, alreadyCompleted: true },
  )
  same(
    await h.getGuardianFamilyFeedbackQuestionnaire({ ...r.slot, locale: 'fr' }),
    r.submitted,
  )
  same(await h.listGuardianFamilyFeedbackCampaigns({ studentId }), r.completed)
  await assert.rejects(t.listFamilyFeedbackComments(target), { status: 403 })
  await assert.rejects(t.getTeacherFamilyFeedbackResult({ targetId }), {
    status: 403,
  })
  same(await t.getTeacherFeedbackSummaries(year), { items: [] })
  const comments = await q.listFamilyFeedbackComments(target)
  assert.ok(comments.comments[0].id)
  r.comments.comments[0].id = comments.comments[0].id
  same(comments, r.comments)
  same(
    await c.closeFamilyFeedbackCampaign({ id, requestId: 'close' }),
    r.closed,
  )
  same(await c.saveFamilyFeedbackThemeDraft(r.theme), r.moderated)
  same(await q.getFamilyFeedbackAggregateReview(target), r.review)
  same(
    await c.publishFamilyFeedbackCampaign({ id, requestId: 'publish' }),
    r.published,
  )
  same(
    await q.getFamilyFeedbackAggregateReview({ campaignId: id }),
    r.aggregate,
  )
  same(await t.listTeacherFamilyFeedbackResults(year), r.results)
  same(await t.getTeacherFeedbackSummaries(year), { items: r.summary })
  same(await t.getTeacherFamilyFeedbackResult({ targetId }), r.personal)
  await read()
  same(await q.getStaffFeedbackHistory(r.filter), r.history)
  same(await q.getStaffFeedbackHistoryExport(r.filter), r.exported)
  same(
    await c.archiveFamilyFeedbackCampaign({ id, requestId: 'archive' }),
    r.archived,
  )
  await assert.rejects(t.getTeacherFamilyFeedbackResult({ targetId }), {
    status: 403,
  })
  await c.createFamilyFeedbackCampaign({
    ...r.input,
    id: 'later',
    requestId: 'another',
  })
  same(
    await c.cancelFamilyFeedbackCampaign({ id: 'later', requestId: 'cancel' }),
    r.cancelled,
  )
  same(
    await c.archiveFamilyFeedbackTemplate({
      id: r.form.id,
      requestId: 'retire',
    }),
    r.retired,
  )
  console.log(
    'PASS confidential family responses, moderation, result suppression and publication',
  )
}
