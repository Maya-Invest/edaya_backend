import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import { createGuardianActorMetadata } from '../../edaya_backend/package/domain-authorization/src/index'
type Fixture = Awaited<ReturnType<typeof createCurriculumTestApp>>
export async function feedbackReference(f: Fixture, teacher: Fixture['app']) {
  const studentId = 's1',
    teacherId = 'teacher-id',
    academicYearId = 'y1'
  const guardian = f.forActor(
    createGuardianActorMetadata({
      schoolId: 'eden',
      academicYearId,
      guardianId: 'guardian-id',
      subjectId: 'family',
      requestId: 'review',
      authenticatedAt: new Date(),
    }),
  )
  const api = f.app.familyFeedbackWorkflow,
    home = guardian.familyFeedbackWorkflow,
    year = { academicYearId }
  const form = {
    id: 'reflection',
    requestId: 'form',
    title: 'Learning environment',
    description: 'Feedback',
    questions: [
      { id: 'pace', label: 'Lesson pace', order: 1 },
      {
        id: 'examples',
        label: 'Examples',
        description: 'Practical examples',
        order: 2,
      },
    ],
    isDefault: true,
  }
  const created = await api.createFamilyFeedbackTemplate(form)
  const change = {
    id: form.id,
    requestId: 'enable',
    description: null,
    allowComment: true,
  }
  const enabled = await api.updateFamilyFeedbackTemplate(change)
  const templates = await api.listFamilyFeedbackTemplates()
  const id = 'term-one'
  const input = {
    ...year,
    academicPeriodId: 'p1',
    id,
    requestId: 'term',
    title: 'Term one',
    classGroupIds: ['a'],
    templateId: form.id,
  }
  const draft = await api.createFamilyFeedbackCampaign(input)
  const edit = {
    id,
    requestId: 'dates',
    title: 'First term',
    opensAt: new Date(Date.now() + 3600000),
    closesAt: new Date(Date.now() + 86400000 * 7),
  }
  const dates = await api.updateFamilyFeedbackCampaign(edit)
  const preview = await api.previewFamilyFeedbackAudience({ campaignId: id })
  const scheduled = await api.scheduleFamilyFeedbackCampaign({
    id,
    requestId: 'schedule',
  })
  const open = await api.openFamilyFeedbackCampaign({ id, requestId: 'open' })
  const detail = await api.getFamilyFeedbackCampaign({ id })
  const list = await api.getStaffFeedbackCampaigns({ ...year, campaignId: id })
  const options = await f.app.getStaffFeedbackOptions(year)
  const targets = await api.getStaffFeedbackTeacherTargets({
    ...year,
    teacherId,
  })
  const available = await home.listGuardianFamilyFeedbackCampaigns({
    studentId,
  })
  const targetId = detail.targets.find((v) => v.teacherId === teacherId)!.id
  const target = { campaignId: id, targetId },
    slot = { ...target, studentId }
  const en = await home.getGuardianFamilyFeedbackQuestionnaire({
    ...slot,
    locale: 'en',
  })
  const fr = await home.getGuardianFamilyFeedbackQuestionnaire({
    ...slot,
    locale: 'fr',
  })
  const answer = {
    ...slot,
    answers: { pace: 5, examples: 'cannot_assess' as const },
    requestId: 'rating',
    comment: '  More workbook examples please. ',
  }
  const receipt = await home.submitFamilyFeedbackResponse(answer as any)
  const submitted = await home.getGuardianFamilyFeedbackQuestionnaire({
    ...slot,
    locale: 'fr',
  })
  const completed = await home.listGuardianFamilyFeedbackCampaigns({
    studentId,
  })
  const comments = await api.listFamilyFeedbackComments(target)
  const closed = await api.closeFamilyFeedbackCampaign({
    id,
    requestId: 'close',
  })
  const theme = {
    ...target,
    requestId: 'theme',
    themeDraft: ' Include more examples ',
  }
  const moderated = await api.saveFamilyFeedbackThemeDraft(theme)
  const review = await api.getFamilyFeedbackAggregateReview(target)
  const published = await api.publishFamilyFeedbackCampaign({
    id,
    requestId: 'publish',
  })
  const aggregate = await api.getFamilyFeedbackAggregateReview({
    campaignId: id,
  })
  const results = await teacher.listTeacherFamilyFeedbackResults(year)
  const summary = await teacher.getTeacherFeedbackSummaries(year)
  const personal = await teacher.getTeacherFamilyFeedbackResult({ targetId })
  const filter = { ...year, lang: 'en' as const }
  const history = await f.app.getStaffFeedbackHistory(filter)
  const exported = await f.app.getStaffFeedbackHistoryExport(filter)
  const archived = await api.archiveFamilyFeedbackCampaign({
    id,
    requestId: 'archive',
  })
  const cancelledId = 'later'
  await api.createFamilyFeedbackCampaign({
    ...input,
    id: cancelledId,
    requestId: 'another',
  })
  const cancelled = await api.cancelFamilyFeedbackCampaign({
    id: cancelledId,
    requestId: 'cancel',
  })
  const retired = await api.archiveFamilyFeedbackTemplate({
    id: form.id,
    requestId: 'retire',
  })
  return {
    form,
    created,
    change,
    enabled,
    templates,
    input,
    draft,
    edit,
    dates,
    preview,
    scheduled,
    open,
    detail,
    list,
    options,
    targets,
    available,
    slot,
    en,
    fr,
    answer,
    receipt,
    submitted,
    completed,
    comments,
    closed,
    theme,
    moderated,
    review,
    published,
    aggregate,
    results,
    summary,
    personal,
    filter,
    history,
    exported,
    archived,
    cancelled,
    retired,
  }
}
