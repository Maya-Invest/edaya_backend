import type {
  FamilyFeedbackCampaignStatus,
  FamilyFeedbackLocale,
} from '@edaya/core'
import type { ArchiveFamilyFeedbackTemplateInput, CreateFamilyFeedbackCampaignInput, CreateFamilyFeedbackTemplateInput, FamilyFeedbackAudiencePreview, FamilyFeedbackCampaignDetailProjection, FamilyFeedbackCampaignIdInput, FamilyFeedbackCampaignProjection, FamilyFeedbackSubmitReceipt, FamilyFeedbackTargetProjection, FamilyFeedbackTemplateProjection, SaveFamilyFeedbackThemeDraftInput, SubmitFamilyFeedbackResponseInput, UpdateFamilyFeedbackCampaignInput, UpdateFamilyFeedbackTemplateInput } from './types'

import { archiveFamilyFeedbackCampaign as archiveFamilyFeedbackCampaignImpl, cancelFamilyFeedbackCampaign as cancelFamilyFeedbackCampaignImpl, closeFamilyFeedbackCampaign as closeFamilyFeedbackCampaignImpl, createFamilyFeedbackCampaign as createFamilyFeedbackCampaignImpl, openFamilyFeedbackCampaign as openFamilyFeedbackCampaignImpl, publishFamilyFeedbackCampaign as publishFamilyFeedbackCampaignImpl, saveFamilyFeedbackThemeDraft as saveFamilyFeedbackThemeDraftImpl, scheduleFamilyFeedbackCampaign as scheduleFamilyFeedbackCampaignImpl, updateFamilyFeedbackCampaign as updateFamilyFeedbackCampaignImpl } from './campaigns'
import { FamilyFeedbackContext } from './context'
import { getFamilyFeedbackAggregateReview as getFamilyFeedbackAggregateReviewImpl, getFamilyFeedbackCampaign as getFamilyFeedbackCampaignImpl, getGuardianFamilyFeedbackQuestionnaire as getGuardianFamilyFeedbackQuestionnaireImpl, getStaffFeedbackCampaigns as getStaffFeedbackCampaignsImpl, getStaffFeedbackTeacherTargets as getStaffFeedbackTeacherTargetsImpl, getTeacherFamilyFeedbackResult as getTeacherFamilyFeedbackResultImpl, listFamilyFeedbackCampaigns as listFamilyFeedbackCampaignsImpl, listFamilyFeedbackComments as listFamilyFeedbackCommentsImpl, listGuardianFamilyFeedbackCampaigns as listGuardianFamilyFeedbackCampaignsImpl, listTeacherFamilyFeedbackResults as listTeacherFamilyFeedbackResultsImpl, previewFamilyFeedbackAudience as previewFamilyFeedbackAudienceImpl } from './family-feedback-reads'

import { submitFamilyFeedbackResponse as submitFamilyFeedbackResponseImpl } from './responses'
import { advanceFamilyFeedbackCampaigns as advanceFamilyFeedbackCampaignsImpl } from './scheduler'
import { archiveFamilyFeedbackTemplate as archiveFamilyFeedbackTemplateImpl, createFamilyFeedbackTemplate as createFamilyFeedbackTemplateImpl, getFamilyFeedbackTemplate as getFamilyFeedbackTemplateImpl, listFamilyFeedbackTemplates as listFamilyFeedbackTemplatesImpl, updateFamilyFeedbackTemplate as updateFamilyFeedbackTemplateImpl } from './templates'

export * from './types'

/** Family feedback use cases; each method delegates to the use-case module that owns it. */
export class FamilyFeedbackServiceWorkflow extends FamilyFeedbackContext {
  createFamilyFeedbackTemplate(input: CreateFamilyFeedbackTemplateInput): Promise<FamilyFeedbackTemplateProjection> { return createFamilyFeedbackTemplateImpl(this, input) }
  updateFamilyFeedbackTemplate(input: UpdateFamilyFeedbackTemplateInput): Promise<FamilyFeedbackTemplateProjection> { return updateFamilyFeedbackTemplateImpl(this, input) }
  archiveFamilyFeedbackTemplate(input: ArchiveFamilyFeedbackTemplateInput): Promise<FamilyFeedbackTemplateProjection> { return archiveFamilyFeedbackTemplateImpl(this, input) }
  listFamilyFeedbackTemplates(input?: { includeArchived?: boolean }): Promise<FamilyFeedbackTemplateProjection[]> { return listFamilyFeedbackTemplatesImpl(this, input) }
  getFamilyFeedbackTemplate(input: { id: string }): Promise<FamilyFeedbackTemplateProjection> { return getFamilyFeedbackTemplateImpl(this, input) }
  createFamilyFeedbackCampaign(input: CreateFamilyFeedbackCampaignInput): Promise<FamilyFeedbackCampaignProjection> { return createFamilyFeedbackCampaignImpl(this, input) }
  updateFamilyFeedbackCampaign(input: UpdateFamilyFeedbackCampaignInput): Promise<FamilyFeedbackCampaignProjection> { return updateFamilyFeedbackCampaignImpl(this, input) }
  scheduleFamilyFeedbackCampaign(input: FamilyFeedbackCampaignIdInput): Promise<FamilyFeedbackCampaignProjection> { return scheduleFamilyFeedbackCampaignImpl(this, input) }
  openFamilyFeedbackCampaign(input: FamilyFeedbackCampaignIdInput, asOf?: Date): Promise<FamilyFeedbackCampaignProjection> { return openFamilyFeedbackCampaignImpl(this, input, asOf) }
  closeFamilyFeedbackCampaign(input: FamilyFeedbackCampaignIdInput, asOf?: Date): Promise<FamilyFeedbackCampaignProjection> { return closeFamilyFeedbackCampaignImpl(this, input, asOf) }
  cancelFamilyFeedbackCampaign(input: FamilyFeedbackCampaignIdInput): Promise<FamilyFeedbackCampaignProjection> { return cancelFamilyFeedbackCampaignImpl(this, input) }
  archiveFamilyFeedbackCampaign(input: FamilyFeedbackCampaignIdInput): Promise<FamilyFeedbackCampaignProjection> { return archiveFamilyFeedbackCampaignImpl(this, input) }
  saveFamilyFeedbackThemeDraft(input: SaveFamilyFeedbackThemeDraftInput): Promise<FamilyFeedbackTargetProjection> { return saveFamilyFeedbackThemeDraftImpl(this, input) }
  publishFamilyFeedbackCampaign(input: FamilyFeedbackCampaignIdInput): Promise<FamilyFeedbackCampaignProjection> { return publishFamilyFeedbackCampaignImpl(this, input) }
  submitFamilyFeedbackResponse(input: SubmitFamilyFeedbackResponseInput): Promise<FamilyFeedbackSubmitReceipt> { return submitFamilyFeedbackResponseImpl(this, input) }
  listFamilyFeedbackCampaigns(input?: { academicYearId?: string, status?: FamilyFeedbackCampaignStatus, teacherId?: string }): Promise<FamilyFeedbackCampaignProjection[]> { return listFamilyFeedbackCampaignsImpl(this, input) }
  getStaffFeedbackCampaigns(input: { academicYearId?: string, campaignId?: string, status?: FamilyFeedbackCampaignStatus, teacherId?: string }) { return getStaffFeedbackCampaignsImpl(this, input) }
  getStaffFeedbackTeacherTargets(input: { teacherId: string, academicYearId?: string }) { return getStaffFeedbackTeacherTargetsImpl(this, input) }
  getFamilyFeedbackCampaign(input: { id: string }): Promise<FamilyFeedbackCampaignDetailProjection> { return getFamilyFeedbackCampaignImpl(this, input) }
  previewFamilyFeedbackAudience(input: {
    campaignId?: string
    academicYearId?: string
    academicPeriodId?: string
    templateId?: string
    classGroupIds?: string[]
  }): Promise<FamilyFeedbackAudiencePreview> { return previewFamilyFeedbackAudienceImpl(this, input) }

  listGuardianFamilyFeedbackCampaigns(input?: { studentId?: string }) { return listGuardianFamilyFeedbackCampaignsImpl(this, input) }
  getGuardianFamilyFeedbackQuestionnaire(input: {
    campaignId: string
    targetId: string
    studentId: string
    locale: FamilyFeedbackLocale
  }) { return getGuardianFamilyFeedbackQuestionnaireImpl(this, input) }

  listFamilyFeedbackComments(input: { campaignId: string, targetId: string }) { return listFamilyFeedbackCommentsImpl(this, input) }
  getFamilyFeedbackAggregateReview(input: { campaignId: string, targetId?: string }) { return getFamilyFeedbackAggregateReviewImpl(this, input) }
  listTeacherFamilyFeedbackResults(input?: { academicYearId?: string }) { return listTeacherFamilyFeedbackResultsImpl(this, input) }
  getTeacherFamilyFeedbackResult(input: { targetId: string }) { return getTeacherFamilyFeedbackResultImpl(this, input) }
  advanceFamilyFeedbackCampaigns(asOf: Date): Promise<{ processed: number, skipped: number }> { return advanceFamilyFeedbackCampaignsImpl(this, asOf) }
}
