import type {
  FamilyFeedbackCampaign,
  FamilyFeedbackLocale,

  FamilyFeedbackSlot,
} from '@edaya/core'
import type { FamilyFeedbackContext } from './context'
import type { FamilyFeedbackAudiencePreview, FamilyFeedbackCampaignDetailProjection, FamilyFeedbackCampaignProjection, FamilyFeedbackTargetAggregateView } from './types'
import {
  FAMILY_FEEDBACK_FAILURES,
  FamilyFeedbackCampaignStatus,
  FamilyFeedbackCommentReadAudit,
  familyFeedbackQuestionnaireCopy,
  familyFeedbackSlotId,
  familyFeedbackSnapshotId,
} from '@edaya/core'
import { requireCurrentGuardianStudentLink } from '../files/profile-photo-access'
import { formatPersonName } from '../notifications/templates/format-notification-variables'
import { loadInBatches } from '../shared/bounded-reads'
import { assertFamilyFeedbackManage, assertFamilyFeedbackModerateTarget, assertFamilyFeedbackRead, denyResourceAccess, resolveAuditActorId } from './access'
import { resolveAudience } from './audience'
import { fail, iso, projectTemplate } from './context'

import {
  feedbackSlotState,
  readGuardianFeedbackCampaigns,
  readStaffFeedbackTeacherTargets,
  readTeacherFeedbackResults,
} from './queries/family-feedback-lists'

export async function listFamilyFeedbackCampaigns(ctx: FamilyFeedbackContext, input: { academicYearId?: string, status?: FamilyFeedbackCampaignStatus, teacherId?: string } = {}): Promise<FamilyFeedbackCampaignProjection[]> {
  await assertFamilyFeedbackRead(ctx.baseService)
  let campaigns = await ctx.campaigns().list({
    ...(input.academicYearId ? { academicYearId: input.academicYearId } : {}),
    ...(input.status ? { status: input.status } : {}),
    $orderBy: [{ field: 'createdAt', direction: 'desc' }],
  })
  if (input.teacherId && campaigns.length) {
    const teacherTargets = await ctx.targets().list({ teacherId: input.teacherId })
    const campaignIds = new Set(teacherTargets.map(t => t.campaignId))
    campaigns = campaigns.filter(c => campaignIds.has(c.id))
  }
  return ctx.projectCampaigns(campaigns)
}

export async function getStaffFeedbackCampaigns(ctx: FamilyFeedbackContext, input: { academicYearId?: string, campaignId?: string, status?: FamilyFeedbackCampaignStatus, teacherId?: string }) {
  return ctx.baseService.atomicExecution.execute(async () => {
    await assertFamilyFeedbackRead(ctx.baseService)
    let campaigns = await ctx.campaigns().list({
      ...(input.campaignId ? { id: input.campaignId } : {}),
      ...(input.academicYearId ? { academicYearId: input.academicYearId } : {}),
      ...(input.status ? { status: input.status } : {}),
      $orderBy: [{ field: 'createdAt', direction: 'desc' }],
    })
    if (input.teacherId && campaigns.length) {
      const teacherTargets = await ctx.targets().list({ teacherId: input.teacherId })
      const campaignIds = new Set(teacherTargets.map(t => t.campaignId))
      campaigns = campaigns.filter(c => campaignIds.has(c.id))
    }
    return ctx.projectCampaigns(campaigns)
  }, { readSnapshot: true })
}

export async function getStaffFeedbackTeacherTargets(ctx: FamilyFeedbackContext, input: { teacherId: string, academicYearId?: string }) {
  return readStaffFeedbackTeacherTargets(ctx.baseService, input)
}

export async function getFamilyFeedbackCampaign(ctx: FamilyFeedbackContext, input: { id: string }): Promise<FamilyFeedbackCampaignDetailProjection> {
  await assertFamilyFeedbackRead(ctx.baseService)
  const campaign = await ctx.requireCampaign(input.id)
  const [projection] = await ctx.projectCampaigns([campaign])
  const [template, targets] = await Promise.all([
    ctx.templates().findById(campaign.templateId),
    ctx.targets().list({ campaignId: campaign.id }),
  ])
  const projectedTargets = await ctx.projectTargets(campaign.id, targets)
  return {
    ...projection!,
    templateSnapshot: campaign.templateSnapshot,
    template: template ? projectTemplate(template) : undefined,
    targets: projectedTargets,
  }
}

export async function previewFamilyFeedbackAudience(ctx: FamilyFeedbackContext, input: {
  campaignId?: string
  academicYearId?: string
  academicPeriodId?: string
  templateId?: string
  classGroupIds?: string[]
}): Promise<FamilyFeedbackAudiencePreview> {
  await assertFamilyFeedbackManage(ctx.baseService)
  const blockers: string[] = []
  let campaign: FamilyFeedbackCampaign | undefined
  let academicYearId = input.academicYearId
  let academicPeriodId = input.academicPeriodId
  let templateId = input.templateId
  let classGroupIds = input.classGroupIds

  if (input.campaignId) {
    campaign = await ctx.requireCampaign(input.campaignId)
    academicYearId = academicYearId ?? campaign.academicYearId
    academicPeriodId = academicPeriodId ?? campaign.academicPeriodId
    templateId = templateId ?? campaign.templateId
    if (classGroupIds === undefined) {
      const rows = await ctx.campaignClasses().list({ campaignId: campaign.id })
      classGroupIds = rows.map(row => row.classGroupId)
    }
  }

  if (!academicYearId) {
    blockers.push(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID)
    return {
      campaignId: campaign?.id ?? '',
      classCount: 0,
      targetCount: 0,
      eligibleStudentCount: 0,
      eligibleSlotCount: 0,
      completedSlotCount: 0,
      warnings: [],
      blockers,
    }
  }

  const template = templateId ? await ctx.templates().findById(templateId) : undefined
  if (!template || template.schoolId !== ctx.schoolId() || template.isArchived)
    blockers.push(FAMILY_FEEDBACK_FAILURES.TEMPLATE_INVALID)

  const uniqueClassIds = [...new Set(classGroupIds ?? [])]
  if (!uniqueClassIds.length)
    blockers.push(FAMILY_FEEDBACK_FAILURES.CLASSES_REQUIRED)

  const period = academicPeriodId
    ? await ctx.repositories.academicPeriods.forSchool!(ctx.schoolId()).findById(academicPeriodId)
    : undefined
  if (academicPeriodId && (!period || period.academicYearId !== academicYearId))
    blockers.push(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID)

  let validClassIds: string[] = []
  if (uniqueClassIds.length) {
    const classes = await loadInBatches(
      uniqueClassIds,
      ids => ctx.repositories.classGroups.forSchool!(ctx.schoolId()).findByIds(ids),
    )
    validClassIds = classes.filter(c => c.schoolId === ctx.schoolId() && c.academicYearId === academicYearId).map(c => c.id)
    if (validClassIds.length !== uniqueClassIds.length)
      blockers.push(FAMILY_FEEDBACK_FAILURES.CLASSES_REQUIRED)
  }

  if (campaign && campaign.status !== FamilyFeedbackCampaignStatus.Draft && campaign.status !== FamilyFeedbackCampaignStatus.Scheduled) {
    const [targets, slots] = await Promise.all([
      ctx.targets().list({ campaignId: campaign.id }),
      ctx.slots().list({ campaignId: campaign.id }),
    ])
    const studentSet = new Set(slots.map(s => s.studentId))
    return {
      campaignId: campaign.id,
      classCount: validClassIds.length,
      targetCount: targets.length,
      eligibleStudentCount: studentSet.size,
      eligibleSlotCount: slots.length,
      completedSlotCount: slots.filter(s => s.isCompleted).length,
      warnings: [],
      blockers: [...new Set(blockers)],
    }
  }

  const audience = validClassIds.length
    ? await resolveAudience(ctx, campaign?.id ?? 'preview', academicYearId, period, validClassIds, new Date())
    : { targets: [], slots: [], eligibleStudentCount: 0, warnings: [] }

  if (validClassIds.length && !audience.targets.length)
    blockers.push(FAMILY_FEEDBACK_FAILURES.NO_TARGETS)
  if (audience.targets.length && !audience.slots.length)
    blockers.push(FAMILY_FEEDBACK_FAILURES.NO_ELIGIBLE_SLOTS)

  return {
    campaignId: campaign?.id ?? '',
    classCount: validClassIds.length,
    targetCount: audience.targets.length,
    eligibleStudentCount: audience.eligibleStudentCount,
    eligibleSlotCount: audience.slots.length,
    completedSlotCount: 0,
    warnings: audience.warnings,
    blockers: [...new Set(blockers)],
  }
}

export function listGuardianFamilyFeedbackCampaigns(ctx: FamilyFeedbackContext, input: { studentId?: string } = {}) {
  return readGuardianFeedbackCampaigns(ctx.baseService, input.studentId)
}

export async function getGuardianFamilyFeedbackQuestionnaire(ctx: FamilyFeedbackContext, input: {
  campaignId: string
  targetId: string
  studentId: string
  locale: FamilyFeedbackLocale
}) {
  if (ctx.baseService.actor.kind !== 'guardian')
    denyResourceAccess()
  const guardianId = ctx.baseService.actor.guardianId
  const campaign = await ctx.requireCampaign(input.campaignId)
  const target = await ctx.requireTarget(campaign.id, input.targetId)
  const slot = await ctx.slots().findById(familyFeedbackSlotId(campaign.id, target.id, input.studentId))
  if (!slot)
    fail(FAMILY_FEEDBACK_FAILURES.ELIGIBILITY_DENIED, 'No questionnaire is available for this student and subject')
  const slotState = await guardianSlotState(ctx, campaign, target.classGroupId, slot, guardianId)
  const student = await ctx.repositories.students.forSchool!(ctx.schoolId()).findById(input.studentId)
  const snapshot = campaign.templateSnapshot
  return {
    campaignId: campaign.id,
    targetId: target.id,
    studentId: input.studentId,
    slotId: slot.id,
    slotState,
    closesAt: iso(campaign.closesAt),
    allowComment: snapshot?.allowComment ?? false,
    templateTitle: snapshot?.title ?? campaign.title,
    templateDescription: snapshot?.description,
    context: {
      campaignTitle: campaign.title,
      studentName: student ? formatPersonName(student.firstName, student.lastName) : 'Student',
      teacherName: target.teacherNameSnapshot,
      subjectName: target.subjectNameSnapshot,
      className: target.classNameSnapshot,
    },
    copy: familyFeedbackQuestionnaireCopy(input.locale),
    questions: slotState === 'open' && snapshot
      ? [...snapshot.questions].sort((a, b) => a.order - b.order)
      : undefined,
    receipt: slotState === 'completed' || slotState === 'already_completed'
      ? { status: 'completed' as const, completedAt: iso(slot.completedAt) }
      : undefined,
  }
}

export async function listFamilyFeedbackComments(ctx: FamilyFeedbackContext, input: { campaignId: string, targetId: string }) {
  const campaign = await ctx.requireCampaign(input.campaignId)
  const target = await ctx.requireTarget(campaign.id, input.targetId)
  await assertFamilyFeedbackModerateTarget(ctx.baseService, target)
  if (!campaign.templateSnapshot?.allowComment)
    fail(FAMILY_FEEDBACK_FAILURES.COMMENTS_DISABLED, 'Comments are disabled for this campaign')
  if (campaign.answersPurgedAt)
    fail(FAMILY_FEEDBACK_FAILURES.PURGED, 'Raw comments have been deleted')
  const actor = ctx.baseService.actor
  await ctx.audit().save(new FamilyFeedbackCommentReadAudit({
    id: crypto.randomUUID(),
    schoolId: campaign.schoolId,
    campaignId: campaign.id,
    targetId: target.id,
    actorId: resolveAuditActorId(actor),
    actorKind: actor.kind,
    subjectId: actor.kind === 'staff' ? actor.subjectId : resolveAuditActorId(actor),
  }))
  const responses = await ctx.responses().list({ campaignId: campaign.id, targetId: target.id })
  return {
    campaignId: campaign.id,
    targetId: target.id,
    comments: responses
      .filter(response => Boolean(response.comment))
      .map(response => ({
        id: response.id,
        comment: response.comment!,
        createdAt: response.createdAt.toISOString(),
      })),
  }
}

export async function getFamilyFeedbackAggregateReview(ctx: FamilyFeedbackContext, input: { campaignId: string, targetId?: string }) {
  await assertFamilyFeedbackRead(ctx.baseService)
  const campaign = await ctx.requireCampaign(input.campaignId)
  const targets = input.targetId
    ? [await ctx.requireTarget(campaign.id, input.targetId)]
    : await ctx.targets().list({ campaignId: campaign.id })

  const snapshots = await loadInBatches(
    targets.map(t => familyFeedbackSnapshotId(t.id)),
    ids => ctx.snapshots().findByIds(ids),
  )
  const snapshotByTarget = new Map(snapshots.map(s => [s.targetId, s]))

  const hasAllSnapshots = targets.length > 0 && targets.every(t => snapshotByTarget.has(t.id))
  if (!hasAllSnapshots) {
    if (campaign.answersPurgedAt)
      fail(FAMILY_FEEDBACK_FAILURES.PURGED, 'Raw answers have already been deleted')
    if (campaign.status !== FamilyFeedbackCampaignStatus.Closed && campaign.status !== FamilyFeedbackCampaignStatus.Open && campaign.status !== FamilyFeedbackCampaignStatus.Published)
      fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Aggregates are available after launch')
    if (!campaign.templateSnapshot)
      fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Campaign template snapshot is missing')
  }

  const items: FamilyFeedbackTargetAggregateView[] = []
  for (const target of targets) {
    const snapshot = snapshotByTarget.get(target.id)
    const payload = snapshot
      ? snapshot.payload
      : await ctx.computeAggregatesForTarget(target, campaign.templateSnapshot!)
    items.push({
      ...payload,
      targetId: target.id,
      classGroupId: target.classGroupId,
      classSubjectId: target.classSubjectId,
      teacherId: target.teacherId,
      subjectId: target.subjectId,
      className: target.classNameSnapshot,
      subjectName: target.subjectNameSnapshot,
      teacherName: target.teacherNameSnapshot,
    })
  }
  items.sort((a, b) => a.className.localeCompare(b.className) || a.subjectName.localeCompare(b.subjectName))

  return {
    campaignId: campaign.id,
    status: campaign.status,
    allowComment: campaign.templateSnapshot?.allowComment ?? false,
    targets: items,
  }
}

export function listTeacherFamilyFeedbackResults(ctx: FamilyFeedbackContext, input: { academicYearId?: string } = {}) {
  return readTeacherFeedbackResults(ctx.baseService, input)
}

export async function getTeacherFamilyFeedbackResult(ctx: FamilyFeedbackContext, input: { targetId: string }) {
  if (ctx.baseService.actor.kind !== 'teacher')
    denyResourceAccess()
  const target = await ctx.targets().findById(input.targetId)
  if (!target || target.schoolId !== ctx.schoolId() || target.teacherId !== ctx.baseService.actor.teacherId)
    denyResourceAccess()
  const campaign = await ctx.requireCampaign(target.campaignId)
  if (campaign.status !== FamilyFeedbackCampaignStatus.Published)
    denyResourceAccess()
  const snapshot = await ctx.snapshots().findById(familyFeedbackSnapshotId(target.id))
  if (!snapshot)
    fail(FAMILY_FEEDBACK_FAILURES.NOT_FOUND, 'Published results are not available')
  return {
    ...snapshot.payload,
    targetId: target.id,
    campaignId: campaign.id,
    campaignTitle: campaign.title,
    academicYearId: campaign.academicYearId,
    academicPeriodId: campaign.academicPeriodId,
    classGroupId: target.classGroupId,
    classSubjectId: target.classSubjectId,
    className: target.classNameSnapshot,
    subjectName: target.subjectNameSnapshot,
    publishedAt: snapshot.publishedAt.toISOString(),
  }
}

async function guardianSlotState(ctx: FamilyFeedbackContext, campaign: FamilyFeedbackCampaign, classGroupId: string, slot: FamilyFeedbackSlot, guardianId: string) {
  if (slot.isCompleted)
    return feedbackSlotState(campaign, slot, guardianId, false)
  try {
    await requireCurrentGuardianStudentLink(ctx.baseService, guardianId, slot.studentId)
    await ctx.assertCurrentEnrollment(campaign, classGroupId, slot.studentId)
  }
  catch {
    return 'revoked' as const
  }
  return feedbackSlotState(campaign, slot, guardianId, true)
}
