import type { FamilyFeedbackContext } from './context'
import type { FamilyFeedbackSubmitReceipt, SubmitFamilyFeedbackResponseInput } from './types'
import {
  FAMILY_FEEDBACK_COMMENT_MAX_CHARS,
  FAMILY_FEEDBACK_FAILURES,
  FamilyFeedbackCampaignStatus,
  FamilyFeedbackResponse,
  familyFeedbackSlotId,
  FamilyFeedbackSlotStatus,
  validateFamilyFeedbackAnswersForQuestions,
} from '@edaya/core'
import { requireCurrentGuardianStudentLink } from '../files/profile-photo-access'
import { denyResourceAccess } from './access'

import { campaignLock, fail } from './context'

export async function submitFamilyFeedbackResponse(ctx: FamilyFeedbackContext, input: SubmitFamilyFeedbackResponseInput): Promise<FamilyFeedbackSubmitReceipt> {
  if (ctx.baseService.actor.kind !== 'guardian')
    denyResourceAccess()
  const guardianId = ctx.baseService.actor.guardianId
  if (input.comment !== undefined && input.comment.length > FAMILY_FEEDBACK_COMMENT_MAX_CHARS)
    fail(FAMILY_FEEDBACK_FAILURES.ANSWER_INVALID, `Comments are limited to ${FAMILY_FEEDBACK_COMMENT_MAX_CHARS} characters`)
  const comment = input.comment?.trim() ? input.comment.trim() : undefined
  return ctx.run({
    command: 'submitFamilyFeedbackResponse',
    requestId: input.requestId,
    input: {
      requestId: input.requestId,
      campaignId: input.campaignId,
      targetId: input.targetId,
      studentId: input.studentId,
      answers: input.answers,
      comment,
    },
    ...campaignLock(input.campaignId, [`family-feedback-target:${input.targetId}`]),
    authorize: async () => {
      await requireCurrentGuardianStudentLink(ctx.baseService, guardianId, input.studentId)
    },
    execute: async () => {
      const now = new Date()
      const campaign = await ctx.requireCampaign(input.campaignId)
      if (campaign.status !== FamilyFeedbackCampaignStatus.Open || (campaign.closesAt && now >= campaign.closesAt))
        fail(FAMILY_FEEDBACK_FAILURES.CLOSED, 'This questionnaire is closed')
      if (!campaign.templateSnapshot)
        fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Campaign template snapshot is missing')
      if (comment && !campaign.templateSnapshot.allowComment)
        fail(FAMILY_FEEDBACK_FAILURES.COMMENTS_DISABLED, 'Comments are disabled for this campaign')
      const validatedAnswers = validateFamilyFeedbackAnswersForQuestions(input.answers, campaign.templateSnapshot.questions)
      if (!validatedAnswers)
        fail(FAMILY_FEEDBACK_FAILURES.ANSWER_INVALID, 'Each template question requires a 1-5 score or cannot_assess')
      const target = await ctx.requireTarget(campaign.id, input.targetId)
      await ctx.assertCurrentEnrollment(campaign, target.classGroupId, input.studentId)
      const { guardian } = await requireCurrentGuardianStudentLink(ctx.baseService, guardianId, input.studentId)
      const slotId = familyFeedbackSlotId(campaign.id, target.id, input.studentId)
      const slot = await ctx.slots().findById(slotId)
      if (!slot)
        fail(FAMILY_FEEDBACK_FAILURES.ELIGIBILITY_DENIED, 'This student was not in the launch snapshot for this subject')
      if (slot.isCompleted) {
        return {
          campaignId: campaign.id,
          targetId: target.id,
          slotId: slot.id,
          studentId: slot.studentId,
          status: 'completed' as const,
          alreadyCompleted: true,
        }
      }
      const completed = slot.copyWith({
        status: FamilyFeedbackSlotStatus.Completed,
        completingGuardianId: guardian.id,
        completedAt: now,
      })
      const response = new FamilyFeedbackResponse({
        id: crypto.randomUUID(),
        schoolId: campaign.schoolId,
        campaignId: campaign.id,
        targetId: target.id,
        slotId: slot.id,
        answers: validatedAnswers,
        comment,
        createdAt: now,
      })
      await ctx.slots().save(completed)
      await ctx.responses().save(response)
      return {
        campaignId: campaign.id,
        targetId: target.id,
        slotId: slot.id,
        studentId: slot.studentId,
        status: 'completed' as const,
        alreadyCompleted: false,
      }
    },
    replay: async (stored) => {
      const result = stored as Omit<FamilyFeedbackSubmitReceipt, 'slotId'>
      await requireCurrentGuardianStudentLink(ctx.baseService, guardianId, result.studentId)
      return {
        ...result,
        slotId: familyFeedbackSlotId(result.campaignId, result.targetId, result.studentId),
      }
    },
    persistResult: result => ({
      campaignId: result.campaignId,
      targetId: result.targetId,
      studentId: result.studentId,
      status: result.status,
      alreadyCompleted: result.alreadyCompleted,
    }),
    audit: result => [{ event: 'family-feedback.submitted', resourceType: 'family-feedback-target', resourceId: result.targetId }],
  })
}
