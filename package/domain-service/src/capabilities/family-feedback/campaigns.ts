import type { FamilyFeedbackContext } from './context'
import type { CreateFamilyFeedbackCampaignInput, FamilyFeedbackCampaignIdInput, FamilyFeedbackCampaignProjection, FamilyFeedbackTargetProjection, SaveFamilyFeedbackThemeDraftInput, UpdateFamilyFeedbackCampaignInput } from './types'
import {
  FAMILY_FEEDBACK_FAILURES,
  FAMILY_FEEDBACK_THEME_DRAFT_MAX_CHARS,
  FamilyFeedbackCampaign,
  FamilyFeedbackCampaignClass,
  familyFeedbackCampaignClassId,
  FamilyFeedbackCampaignStatus,
  FamilyFeedbackSnapshot,
  familyFeedbackSnapshotId,
} from '@edaya/core'
import { loadInBatches } from '../shared/bounded-reads'

import {
  assertFamilyFeedbackManage,
  assertFamilyFeedbackModerateTarget,
  assertFamilyFeedbackPublish,
  isFamilyFeedbackSystemActor,
} from './access'
import { resolveAudience } from './audience'
import { campaignLock, fail } from './context'
import {
  cancelFamilyFeedbackCampaignNotifications,
  notifyFamilyFeedbackOpened,
  notifyFamilyFeedbackPublished,
} from './notifications'

export async function createFamilyFeedbackCampaign(ctx: FamilyFeedbackContext, input: CreateFamilyFeedbackCampaignInput): Promise<FamilyFeedbackCampaignProjection> {
  const id = input.id ?? crypto.randomUUID()
  const campaign = await ctx.run({
    command: 'createFamilyFeedbackCampaign',
    requestId: input.requestId,
    input,
    ...campaignLock(id),
    authorize: () => assertFamilyFeedbackManage(ctx.baseService),
    execute: async () => {
      await validateYearAndPeriod(ctx, input.academicYearId, input.academicPeriodId)
      await ctx.requireActiveTemplate(input.templateId)
      const classIds = await validateClassGroupIds(ctx, input.academicYearId, input.classGroupIds)
      const created = new FamilyFeedbackCampaign({
        id,
        schoolId: ctx.schoolId(),
        title: input.title,
        academicYearId: input.academicYearId,
        academicPeriodId: input.academicPeriodId,
        templateId: input.templateId,
        status: FamilyFeedbackCampaignStatus.Draft,
        opensAt: input.opensAt,
        closesAt: input.closesAt,
      })
      assertScheduleWindow(created)
      await ctx.campaigns().save(created)
      await replaceCampaignClasses(ctx, created.id, classIds)
      return created
    },
    replay: async stored => ctx.requireCampaign((stored as { id: string }).id),
    persistResult: result => ({ id: result.id, status: result.status }),
    audit: result => [{ event: 'family-feedback.created', resourceType: 'family-feedback-campaign', resourceId: result.id }],
  })
  return (await ctx.projectCampaigns([campaign]))[0]!
}

export async function updateFamilyFeedbackCampaign(ctx: FamilyFeedbackContext, input: UpdateFamilyFeedbackCampaignInput): Promise<FamilyFeedbackCampaignProjection> {
  const campaign = await ctx.run({
    command: 'updateFamilyFeedbackCampaign',
    requestId: input.requestId,
    input,
    ...campaignLock(input.id),
    authorize: () => assertFamilyFeedbackManage(ctx.baseService),
    execute: async () => {
      const existing = await ctx.requireCampaign(input.id)
      if (!existing.isMutable)
        fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Only draft or scheduled campaigns can be updated')
      const nextPeriodId = input.academicPeriodId === null
        ? undefined
        : (input.academicPeriodId ?? existing.academicPeriodId)
      await validateYearAndPeriod(ctx, existing.academicYearId, nextPeriodId)
      const nextTemplateId = input.templateId ?? existing.templateId
      await ctx.requireActiveTemplate(nextTemplateId)
      let validatedClassIds: string[] | undefined
      if (input.classGroupIds !== undefined)
        validatedClassIds = await validateClassGroupIds(ctx, existing.academicYearId, input.classGroupIds)
      const updated = existing.copyWith({
        title: input.title ?? existing.title,
        academicPeriodId: nextPeriodId,
        templateId: nextTemplateId,
        opensAt: input.opensAt === null ? undefined : (input.opensAt ?? existing.opensAt),
        closesAt: input.closesAt === null ? undefined : (input.closesAt ?? existing.closesAt),
      })
      if (updated.status === FamilyFeedbackCampaignStatus.Scheduled && (!updated.opensAt || !updated.closesAt))
        fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'A scheduled campaign requires opensAt and closesAt')
      assertScheduleWindow(updated)
      await ctx.campaigns().save(updated)
      if (validatedClassIds)
        await replaceCampaignClasses(ctx, updated.id, validatedClassIds)
      return updated
    },
    replay: async stored => ctx.requireCampaign((stored as { id: string }).id),
    persistResult: result => ({ id: result.id, status: result.status }),
    audit: result => [{ event: 'family-feedback.updated', resourceType: 'family-feedback-campaign', resourceId: result.id }],
  })
  return (await ctx.projectCampaigns([campaign]))[0]!
}

export async function scheduleFamilyFeedbackCampaign(ctx: FamilyFeedbackContext, input: FamilyFeedbackCampaignIdInput): Promise<FamilyFeedbackCampaignProjection> {
  return transition(ctx, input, 'scheduleFamilyFeedbackCampaign', 'family-feedback.scheduled', async (existing) => {
    if (existing.status !== FamilyFeedbackCampaignStatus.Draft)
      fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Only drafts can be scheduled')
    if (!existing.opensAt || !existing.closesAt)
      fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'A schedule requires opensAt and closesAt')
    assertScheduleWindow(existing)
    await ctx.requireActiveTemplate(existing.templateId)
    const classes = await ctx.campaignClasses().list({ campaignId: existing.id })
    if (!classes.length)
      fail(FAMILY_FEEDBACK_FAILURES.CLASSES_REQUIRED, 'Select at least one class before scheduling')
    return existing.copyWith({ status: FamilyFeedbackCampaignStatus.Scheduled })
  })
}

export async function openFamilyFeedbackCampaign(ctx: FamilyFeedbackContext, input: FamilyFeedbackCampaignIdInput, asOf = new Date()): Promise<FamilyFeedbackCampaignProjection> {
  return transition(ctx, input, 'openFamilyFeedbackCampaign', 'family-feedback.opened', async (existing, now) => {
    if (existing.status !== FamilyFeedbackCampaignStatus.Draft && existing.status !== FamilyFeedbackCampaignStatus.Scheduled)
      fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Only draft or scheduled campaigns can open')
    if (existing.closesAt && now >= existing.closesAt)
      fail(FAMILY_FEEDBACK_FAILURES.CLOSED, 'The campaign cutoff has already passed')
    const template = await ctx.requireActiveTemplate(existing.templateId)
    const classes = await ctx.campaignClasses().list({ campaignId: existing.id })
    if (!classes.length)
      fail(FAMILY_FEEDBACK_FAILURES.CLASSES_REQUIRED, 'Select at least one class before opening')
    const period = existing.academicPeriodId
      ? await ctx.repositories.academicPeriods.forSchool!(ctx.schoolId()).findById(existing.academicPeriodId)
      : undefined
    const audience = await resolveAudience(ctx, existing.id, existing.academicYearId, period, classes.map(c => c.classGroupId), now)
    if (!audience.targets.length)
      fail(FAMILY_FEEDBACK_FAILURES.NO_TARGETS, 'No active subject teacher assignments exist for the selected classes')
    if (!audience.slots.length)
      fail(FAMILY_FEEDBACK_FAILURES.NO_ELIGIBLE_SLOTS, 'No eligible students are enrolled in the selected classes and subjects')

    const opened = existing.copyWith({
      status: FamilyFeedbackCampaignStatus.Open,
      templateSnapshot: template.toSnapshot(),
      openedAt: now,
      opensAt: existing.opensAt ?? now,
    })
    const existingTargets = await ctx.targets().list({ campaignId: opened.id })
    if (!existingTargets.length)
      await ctx.targets().batchSave(audience.targets)
    const existingSlots = await ctx.slots().list({ campaignId: opened.id })
    const slotsToNotify = existingSlots.length ? existingSlots : audience.slots
    if (!existingSlots.length)
      await ctx.slots().batchSave(audience.slots)
    await notifyFamilyFeedbackOpened(ctx.baseService, opened, slotsToNotify)
    return opened
  }, asOf)
}

export async function closeFamilyFeedbackCampaign(ctx: FamilyFeedbackContext, input: FamilyFeedbackCampaignIdInput, asOf = new Date()): Promise<FamilyFeedbackCampaignProjection> {
  return transition(ctx, input, 'closeFamilyFeedbackCampaign', 'family-feedback.closed', async (existing, now) => {
    if (existing.status !== FamilyFeedbackCampaignStatus.Open)
      fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Only open campaigns can close')
    const closed = existing.copyWith({ status: FamilyFeedbackCampaignStatus.Closed, closedAt: now })
    await cancelFamilyFeedbackCampaignNotifications(ctx.baseService, closed)
    return closed
  }, asOf)
}

export async function cancelFamilyFeedbackCampaign(ctx: FamilyFeedbackContext, input: FamilyFeedbackCampaignIdInput): Promise<FamilyFeedbackCampaignProjection> {
  return transition(ctx, input, 'cancelFamilyFeedbackCampaign', 'family-feedback.cancelled', async (existing, now) => {
    if (!existing.isCancellable)
      fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'This campaign cannot be cancelled')
    const cancelled = existing.copyWith({ status: FamilyFeedbackCampaignStatus.Cancelled, cancelledAt: now })
    await cancelFamilyFeedbackCampaignNotifications(ctx.baseService, cancelled)
    return cancelled
  })
}

export async function archiveFamilyFeedbackCampaign(ctx: FamilyFeedbackContext, input: FamilyFeedbackCampaignIdInput): Promise<FamilyFeedbackCampaignProjection> {
  return transition(ctx, input, 'archiveFamilyFeedbackCampaign', 'family-feedback.archived', async (existing, now) => {
    if (existing.status !== FamilyFeedbackCampaignStatus.Published && existing.status !== FamilyFeedbackCampaignStatus.Cancelled)
      fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Only published or cancelled campaigns can be archived')
    return existing.copyWith({ status: FamilyFeedbackCampaignStatus.Archived, archivedAt: now })
  })
}

export async function saveFamilyFeedbackThemeDraft(ctx: FamilyFeedbackContext, input: SaveFamilyFeedbackThemeDraftInput): Promise<FamilyFeedbackTargetProjection> {
  const target = await ctx.run({
    command: 'saveFamilyFeedbackThemeDraft',
    requestId: input.requestId,
    input,
    ...campaignLock(input.campaignId, [`family-feedback-target:${input.targetId}`]),
    authorize: async () => {
      const target = await ctx.requireTarget(input.campaignId, input.targetId)
      await assertFamilyFeedbackModerateTarget(ctx.baseService, target)
    },
    execute: async () => {
      const campaign = await ctx.requireCampaign(input.campaignId)
      if (!campaign.templateSnapshot?.allowComment)
        fail(FAMILY_FEEDBACK_FAILURES.COMMENTS_DISABLED, 'Moderation is disabled when comments are off')
      if (campaign.status !== FamilyFeedbackCampaignStatus.Closed)
        fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Themes can be drafted after close and before publish')
      if (campaign.answersPurgedAt)
        fail(FAMILY_FEEDBACK_FAILURES.PURGED, 'Raw answers have already been deleted')
      const trimmed = input.themeDraft.trim()
      if (!trimmed || trimmed.length > FAMILY_FEEDBACK_THEME_DRAFT_MAX_CHARS)
        fail(FAMILY_FEEDBACK_FAILURES.ANSWER_INVALID, `Theme draft must be between 1 and ${FAMILY_FEEDBACK_THEME_DRAFT_MAX_CHARS} characters`)
      const existingTarget = await ctx.requireTarget(campaign.id, input.targetId)
      const updated = existingTarget.copyWith({ themeDraft: trimmed })
      await ctx.targets().save(updated)
      return updated
    },
    replay: async stored => ctx.requireTarget((stored as { campaignId: string, targetId: string }).campaignId, (stored as { campaignId: string, targetId: string }).targetId),
    persistResult: result => ({ campaignId: result.campaignId, targetId: result.id }),
    audit: result => [{ event: 'family-feedback.theme-drafted', resourceType: 'family-feedback-target', resourceId: result.id }],
  })
  return (await ctx.projectTargets(input.campaignId, [target]))[0]!
}

export async function publishFamilyFeedbackCampaign(ctx: FamilyFeedbackContext, input: FamilyFeedbackCampaignIdInput): Promise<FamilyFeedbackCampaignProjection> {
  const campaign = await ctx.run({
    command: 'publishFamilyFeedbackCampaign',
    requestId: input.requestId,
    input,
    ...campaignLock(input.id),
    authorize: () => assertFamilyFeedbackPublish(ctx.baseService),
    execute: async () => {
      const existing = await ctx.requireCampaign(input.id)
      if (existing.status !== FamilyFeedbackCampaignStatus.Closed)
        fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Only closed campaigns can be published')
      if (existing.answersPurgedAt)
        fail(FAMILY_FEEDBACK_FAILURES.PURGED, 'Raw answers have already been deleted')
      if (!existing.templateSnapshot)
        fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Campaign template snapshot is missing')
      const now = new Date()
      const targets = await ctx.targets().list({ campaignId: existing.id })
      const publishedByStaffId = ctx.baseService.actor.kind === 'staff' ? ctx.baseService.actor.staffMemberId : 'system'
      const snapshots: FamilyFeedbackSnapshot[] = []
      for (const target of targets) {
        const payload = await ctx.computeAggregatesForTarget(target, existing.templateSnapshot)
        snapshots.push(new FamilyFeedbackSnapshot({
          id: familyFeedbackSnapshotId(target.id),
          schoolId: existing.schoolId,
          campaignId: existing.id,
          targetId: target.id,
          teacherId: target.teacherId,
          payload,
          publishedAt: now,
          publishedByStaffId,
        }))
      }
      if (snapshots.length)
        await ctx.snapshots().batchSave(snapshots)
      const published = existing.copyWith({ status: FamilyFeedbackCampaignStatus.Published, publishedAt: now })
      await ctx.campaigns().save(published)
      await notifyFamilyFeedbackPublished(ctx.baseService, published, targets)
      return published
    },
    replay: async stored => ctx.requireCampaign((stored as { id: string }).id),
    persistResult: result => ({ id: result.id, status: result.status }),
    audit: result => [{ event: 'family-feedback.published', resourceType: 'family-feedback-campaign', resourceId: result.id }],
  })
  return (await ctx.projectCampaigns([campaign]))[0]!
}

async function transition(ctx: FamilyFeedbackContext, input: FamilyFeedbackCampaignIdInput, command: string, event: string, mutate: (existing: FamilyFeedbackCampaign, now: Date) => Promise<FamilyFeedbackCampaign>, now = new Date()): Promise<FamilyFeedbackCampaignProjection> {
  const campaign = await ctx.run({
    command,
    requestId: input.requestId,
    input: { requestId: input.requestId, id: input.id },
    ...campaignLock(input.id),
    authorize: async () => {
      if (!isFamilyFeedbackSystemActor(ctx.baseService))
        await assertFamilyFeedbackManage(ctx.baseService)
    },
    execute: async () => {
      const existing = await ctx.requireCampaign(input.id)
      const next = await mutate(existing, now)
      await ctx.campaigns().save(next)
      return next
    },
    replay: async stored => ctx.requireCampaign((stored as { id: string }).id),
    persistResult: result => ({ id: result.id, status: result.status }),
    audit: result => [{ event, resourceType: 'family-feedback-campaign', resourceId: result.id }],
  })
  return (await ctx.projectCampaigns([campaign]))[0]!
}

async function validateYearAndPeriod(ctx: FamilyFeedbackContext, academicYearId: string, academicPeriodId?: string): Promise<void> {
  const year = await ctx.repositories.academicYears.forSchool!(ctx.schoolId()).findById(academicYearId)
  if (!year || year.schoolId !== ctx.schoolId())
    fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Academic year was not found')
  if (academicPeriodId) {
    const period = await ctx.repositories.academicPeriods.forSchool!(ctx.schoolId()).findById(academicPeriodId)
    if (!period || period.schoolId !== ctx.schoolId() || period.academicYearId !== academicYearId)
      fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Academic period must belong to the selected academic year')
  }
}

async function validateClassGroupIds(ctx: FamilyFeedbackContext, academicYearId: string, rawIds: readonly string[]): Promise<string[]> {
  const uniqueIds = [...new Set(rawIds.map(id => id.trim()).filter(Boolean))]
  if (!uniqueIds.length)
    fail(FAMILY_FEEDBACK_FAILURES.CLASSES_REQUIRED, 'Select at least one class group')
  const groups = await loadInBatches(
    uniqueIds,
    ids => ctx.repositories.classGroups.forSchool!(ctx.schoolId()).findByIds(ids),
  )
  const validIds = new Set(
    groups.filter(g => g.schoolId === ctx.schoolId() && g.academicYearId === academicYearId).map(g => g.id),
  )
  if (validIds.size !== uniqueIds.length)
    fail(FAMILY_FEEDBACK_FAILURES.CLASSES_REQUIRED, 'Every selected class group must belong to the selected academic year')
  return uniqueIds
}

async function replaceCampaignClasses(ctx: FamilyFeedbackContext, campaignId: string, classGroupIds: readonly string[]): Promise<void> {
  const existing = await ctx.campaignClasses().list({ campaignId })
  if (existing.length)
    await ctx.campaignClasses().batchDelete(existing.map(row => row.id))
  const rows = classGroupIds.map(classGroupId => new FamilyFeedbackCampaignClass({
    id: familyFeedbackCampaignClassId(campaignId, classGroupId),
    schoolId: ctx.schoolId(),
    campaignId,
    classGroupId,
  }))
  if (rows.length)
    await ctx.campaignClasses().batchSave(rows)
}

function assertScheduleWindow(campaign: FamilyFeedbackCampaign): void {
  if (campaign.opensAt && campaign.closesAt && campaign.closesAt <= campaign.opensAt)
    fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'closesAt must be after opensAt')
}
