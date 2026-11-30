import type {

  FamilyFeedbackCampaign,
} from '@edaya/core'
import type { FamilyFeedbackContext } from './context'
import {
  BusinessRuleViolationError,
  FAMILY_FEEDBACK_PURGE_WARN_MS,
  FAMILY_FEEDBACK_RETENTION_MS,
  FamilyFeedbackCampaignStatus,
  familyFeedbackReminderTimes,
  FamilyFeedbackSlotStatus,
} from '@edaya/core'
import { AuthorizationError, denyResourceAccess, isFamilyFeedbackSystemActor } from './access'
import { closeFamilyFeedbackCampaign, openFamilyFeedbackCampaign } from './campaigns'
import {
  notifyFamilyFeedbackPurgeWarning,
  notifyFamilyFeedbackReminder,
  staffIdsWithCampaignManage,
} from './notifications'

export async function advanceFamilyFeedbackCampaigns(ctx: FamilyFeedbackContext, asOf: Date): Promise<{ processed: number, skipped: number }> {
  if (!isFamilyFeedbackSystemActor(ctx.baseService))
    denyResourceAccess()
  let processed = 0
  let skipped = 0
  const campaigns = await ctx.campaigns().list({})
  for (const campaign of campaigns) {
    try {
      if (campaign.status === FamilyFeedbackCampaignStatus.Scheduled && campaign.opensAt && campaign.opensAt <= asOf) {
        if (campaign.closesAt && campaign.closesAt <= asOf) {
          skipped += 1
          continue
        }
        await openFamilyFeedbackCampaign(ctx, { requestId: `family-feedback.open:${campaign.id}`, id: campaign.id }, asOf)
        processed += 1
        continue
      }
      if (campaign.status === FamilyFeedbackCampaignStatus.Open && campaign.closesAt && campaign.closesAt <= asOf) {
        await closeFamilyFeedbackCampaign(ctx, { requestId: `family-feedback.close:${campaign.id}`, id: campaign.id }, asOf)
        processed += 1
        continue
      }
      if (campaign.status === FamilyFeedbackCampaignStatus.Open && campaign.openedAt && campaign.closesAt) {
        await dispatchDueReminders(ctx, campaign, asOf)
        processed += 1
        continue
      }
      if (
        (campaign.status === FamilyFeedbackCampaignStatus.Closed
          || campaign.status === FamilyFeedbackCampaignStatus.Cancelled
          || campaign.status === FamilyFeedbackCampaignStatus.Published)
        && campaign.retentionAnchorAt
      ) {
        const cutoff = new Date(campaign.retentionAnchorAt.getTime() + FAMILY_FEEDBACK_RETENTION_MS)
        const warnAt = new Date(cutoff.getTime() - FAMILY_FEEDBACK_PURGE_WARN_MS)
        if (!campaign.answersPurgedAt && asOf >= cutoff) {
          await purgeAnswers(ctx, campaign)
          processed += 1
          continue
        }
        if (!campaign.answersPurgedAt && asOf >= warnAt && asOf < cutoff) {
          await notifyFamilyFeedbackPurgeWarning(
            ctx.baseService,
            campaign,
            cutoff.toISOString().slice(0, 10),
            await staffIdsWithCampaignManage(ctx.baseService, campaign.academicYearId),
          )
          processed += 1
          continue
        }
      }
      skipped += 1
    }
    catch (error) {
      if (error instanceof BusinessRuleViolationError || error instanceof AuthorizationError) {
        skipped += 1
        continue
      }
      throw error
    }
  }
  return { processed, skipped }
}

async function dispatchDueReminders(ctx: FamilyFeedbackContext, campaign: FamilyFeedbackCampaign, asOf: Date): Promise<void> {
  if (!campaign.openedAt || !campaign.closesAt)
    return
  const times = familyFeedbackReminderTimes(campaign.openedAt, campaign.closesAt)
  const openSlots = await ctx.slots().list({ campaignId: campaign.id, status: FamilyFeedbackSlotStatus.Open })
  if (!openSlots.length)
    return
  for (const time of times) {
    if (time.at > asOf)
      continue
    await notifyFamilyFeedbackReminder(ctx.baseService, campaign, openSlots, time.kind)
  }
}

async function purgeAnswers(ctx: FamilyFeedbackContext, campaign: FamilyFeedbackCampaign): Promise<void> {
  const responses = await ctx.responses().list({ campaignId: campaign.id })
  if (responses.length)
    await ctx.responses().batchDelete(responses.map(response => response.id))
  const slots = await ctx.slots().list({ campaignId: campaign.id })
  for (const slot of slots) {
    if (slot.completingGuardianId)
      await ctx.slots().save(slot.copyWith({ completingGuardianId: undefined }))
  }
  await ctx.campaigns().save(campaign.copyWith({ answersPurgedAt: new Date() }))
}
