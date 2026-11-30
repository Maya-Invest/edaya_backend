import type {
  CommandJson,
  FamilyFeedbackCampaign,
  FamilyFeedbackTarget,

  FamilyFeedbackTemplate,
  FamilyFeedbackTemplateSnapshot,
} from '@edaya/core'
import type { BaseSchoolService } from '../../services/base-school-service'
import type { FamilyFeedbackCampaignProjection, FamilyFeedbackTargetProjection, FamilyFeedbackTemplateProjection } from './types'
import {
  BusinessRuleViolationError,
  FAMILY_FEEDBACK_FAILURES,
  familyFeedbackSnapshotId,
  StudentClassEnrollmentStatus,
} from '@edaya/core'
import { schoolCommandScope } from '../../services/commands/school-command-scope'
import { pickWorkflowRepositories } from '../../services/runtime/workflow-repository-catalog'
import { groupByKey, loadInBatches } from '../shared/bounded-reads'
import {
  isEvaluatedSubject,
} from './access'
import { computeTargetAggregates } from './compute-campaign-aggregates'

export function fail(code: string, message: string): never {
  throw new BusinessRuleViolationError(code, message)
}

export function campaignLock(campaignId: string, extra: readonly string[] = []) {
  return { lockKeys: [`family-feedback-campaign:${campaignId}`, ...extra] }
}

export function templateLock(schoolId: string, templateId: string) {
  return { lockKeys: [`family-feedback-template-school:${schoolId}`, `family-feedback-template:${templateId}`] }
}

export function iso(value: Date | undefined): string | undefined {
  return value?.toISOString()
}

export function projectTemplate(template: FamilyFeedbackTemplate): FamilyFeedbackTemplateProjection {
  return {
    id: template.id,
    title: template.title,
    description: template.description,
    questions: [...template.questions].sort((a, b) => a.order - b.order),
    allowComment: template.allowComment,
    isDefault: template.isDefault,
    archivedAt: iso(template.archivedAt),
    createdAt: template.createdAt.toISOString(),
    updatedAt: template.updatedAt.toISOString(),
  }
}

/** Repository access, lookups and projections shared by the family-feedback use cases. */
export class FamilyFeedbackContext {
  readonly repositories
  constructor(readonly baseService: BaseSchoolService) {
    this.repositories = pickWorkflowRepositories('familyFeedback', baseService.repositories)
  }

  schoolId() {
    return this.baseService.actor.schoolId
  }

  templates() {
    return this.repositories.familyFeedbackTemplates.forSchool!(this.schoolId())
  }

  campaigns() {
    return this.repositories.familyFeedbackCampaigns.forSchool!(this.schoolId())
  }

  campaignClasses() {
    return this.repositories.familyFeedbackCampaignClasses.forSchool!(this.schoolId())
  }

  targets() {
    return this.repositories.familyFeedbackTargets.forSchool!(this.schoolId())
  }

  slots() {
    return this.repositories.familyFeedbackSlots.forSchool!(this.schoolId())
  }

  responses() {
    return this.repositories.familyFeedbackResponses.forSchool!(this.schoolId())
  }

  snapshots() {
    return this.repositories.familyFeedbackSnapshots.forSchool!(this.schoolId())
  }

  audit() {
    return this.repositories.familyFeedbackCommentReadAudit.forSchool!(this.schoolId())
  }

  async requireTemplate(id: string): Promise<FamilyFeedbackTemplate> {
    const template = await this.templates().findById(id)
    if (!template || template.schoolId !== this.schoolId())
      fail(FAMILY_FEEDBACK_FAILURES.NOT_FOUND, 'Family feedback template was not found')
    return template
  }

  async requireActiveTemplate(id: string): Promise<FamilyFeedbackTemplate> {
    const template = await this.templates().findById(id)
    if (!template || template.schoolId !== this.schoolId() || template.isArchived)
      fail(FAMILY_FEEDBACK_FAILURES.TEMPLATE_INVALID, 'An active family feedback template is required')
    return template
  }

  async requireCampaign(id: string): Promise<FamilyFeedbackCampaign> {
    const campaign = await this.campaigns().findById(id)
    if (!campaign || campaign.schoolId !== this.schoolId())
      fail(FAMILY_FEEDBACK_FAILURES.NOT_FOUND, 'Family feedback campaign was not found')
    return campaign
  }

  async requireTarget(campaignId: string, targetId: string): Promise<FamilyFeedbackTarget> {
    const target = await this.targets().findById(targetId)
    if (!target || target.schoolId !== this.schoolId() || target.campaignId !== campaignId)
      fail(FAMILY_FEEDBACK_FAILURES.NOT_FOUND, 'Family feedback target was not found')
    return target
  }

  async run<Result, Stored extends CommandJson>(options: {
    command: string
    requestId: string
    input: unknown
    lockKeys: readonly string[]
    authorize: () => Promise<void>
    execute: () => Promise<Result>
    replay: (stored: Stored) => Promise<Result>
    persistResult: (result: Result) => Stored
    audit: (result: Result) => readonly { event: string, resourceType: string, resourceId: string }[]
    outbox?: (result: Result) => readonly { id: string, kind: string, version: number, resourceType: string, resourceId: string }[]
  }): Promise<Result> {
    return this.baseService.commandExecution.execute({
      scope: await schoolCommandScope(this.baseService.actor, options.command, options.requestId),
      input: options.input,
      resultMode: 'ordinary',
      lockKeys: [...options.lockKeys],
      authorize: options.authorize,
      execute: options.execute,
      replay: options.replay,
      persistResult: options.persistResult,
      audit: options.audit,
      outbox: options.outbox,
    })
  }

  async computeAggregatesForTarget(target: FamilyFeedbackTarget, templateSnapshot: FamilyFeedbackTemplateSnapshot) {
    return computeTargetAggregates({
      slots: this.slots(),
      responses: this.responses(),
      guardians: this.repositories.guardians.forSchool!(this.schoolId()),
    }, target, templateSnapshot)
  }

  async assertCurrentEnrollment(campaign: FamilyFeedbackCampaign, classGroupId: string, studentId: string): Promise<void> {
    const enrollments = await this.repositories.enrollments.forSchool!(this.schoolId()).list({
      studentId,
      classGroupId,
      academicYearId: campaign.academicYearId,
      status: StudentClassEnrollmentStatus.Active,
    })
    if (!enrollments.length)
      fail(FAMILY_FEEDBACK_FAILURES.ELIGIBILITY_DENIED, 'The student is no longer enrolled in this class')
  }

  async projectCampaigns(campaigns: readonly FamilyFeedbackCampaign[]): Promise<FamilyFeedbackCampaignProjection[]> {
    if (!campaigns.length)
      return []
    const campaignIds = campaigns.map(c => c.id)
    const templateIds = campaigns.map(c => c.templateId)
    const [templates, classRows, targetRows, slotRows] = await Promise.all([
      loadInBatches(templateIds, ids => this.templates().findByIds(ids)),
      loadInBatches(campaignIds, ids => this.campaignClasses().list({ campaignId: { $in: ids } })),
      loadInBatches(campaignIds, ids => this.targets().list({ campaignId: { $in: ids } })),
      loadInBatches(campaignIds, ids => this.slots().list({ campaignId: { $in: ids } })),
    ])
    const templateById = new Map(templates.map(t => [t.id, t]))
    const classesByCampaign = groupByKey(classRows, r => r.campaignId)
    const targetsByCampaign = groupByKey(targetRows, r => r.campaignId)
    const slotsByCampaign = groupByKey(slotRows, r => r.campaignId)

    return campaigns.map((campaign) => {
      const template = templateById.get(campaign.templateId)
      const classGroupIds = (classesByCampaign.get(campaign.id) ?? []).map(r => r.classGroupId)
      const targets = targetsByCampaign.get(campaign.id) ?? []
      const slots = slotsByCampaign.get(campaign.id) ?? []
      return {
        id: campaign.id,
        title: campaign.title,
        status: campaign.status,
        academicYearId: campaign.academicYearId,
        academicPeriodId: campaign.academicPeriodId,
        templateId: campaign.templateId,
        templateTitle: campaign.templateSnapshot?.title ?? template?.title ?? '',
        allowComment: campaign.templateSnapshot?.allowComment ?? template?.allowComment ?? false,
        classGroupIds,
        classCount: classGroupIds.length,
        targetCount: targets.length,
        eligibleSlotCount: slots.length,
        completedSlotCount: slots.filter(s => s.isCompleted).length,
        opensAt: iso(campaign.opensAt),
        closesAt: iso(campaign.closesAt),
        openedAt: iso(campaign.openedAt),
        closedAt: iso(campaign.closedAt),
        cancelledAt: iso(campaign.cancelledAt),
        publishedAt: iso(campaign.publishedAt),
        archivedAt: iso(campaign.archivedAt),
        answersPurgedAt: iso(campaign.answersPurgedAt),
        createdAt: campaign.createdAt.toISOString(),
        updatedAt: campaign.updatedAt.toISOString(),
      }
    })
  }

  async projectTargets(campaignId: string, targets: readonly FamilyFeedbackTarget[]): Promise<FamilyFeedbackTargetProjection[]> {
    if (!targets.length)
      return []
    const [slots, responses, snapshots] = await Promise.all([
      this.slots().list({ campaignId }),
      this.responses().list({ campaignId }),
      loadInBatches(targets.map(t => familyFeedbackSnapshotId(t.id)), ids => this.snapshots().findByIds(ids)),
    ])
    const slotsByTarget = groupByKey(slots, s => s.targetId)
    const responsesByTarget = groupByKey(responses, r => r.targetId)
    const snapshotIds = new Set(snapshots.map(s => s.targetId))

    let hasModeratePermission = false
    if (this.baseService.actor.kind === 'staff') {
      try {
        await this.baseService.access.familyFeedback.assertModerate()
        hasModeratePermission = true
      }
      catch {
        hasModeratePermission = false
      }
    }

    const projected: FamilyFeedbackTargetProjection[] = []
    for (const target of targets) {
      const targetSlots = slotsByTarget.get(target.id) ?? []
      const targetResponses = responsesByTarget.get(target.id) ?? []
      const selfEvaluated = await isEvaluatedSubject(this.baseService, target.teacherId)
      projected.push({
        id: target.id,
        campaignId: target.campaignId,
        classGroupId: target.classGroupId,
        classSubjectId: target.classSubjectId,
        teacherAssignmentId: target.teacherAssignmentId,
        teacherId: target.teacherId,
        subjectId: target.subjectId,
        classNameSnapshot: target.classNameSnapshot,
        subjectNameSnapshot: target.subjectNameSnapshot,
        teacherNameSnapshot: target.teacherNameSnapshot,
        ...(selfEvaluated ? {} : target.themeDraft ? { themeDraft: target.themeDraft } : {}),
        eligibleSlotCount: targetSlots.length,
        completedSlotCount: targetSlots.filter(s => s.isCompleted).length,
        commentCount: targetResponses.filter(r => Boolean(r.comment)).length,
        hasSnapshot: snapshotIds.has(target.id),
        canModerate: hasModeratePermission && !selfEvaluated,
      })
    }
    return projected.sort((a, b) =>
      a.classNameSnapshot.localeCompare(b.classNameSnapshot)
      || a.subjectNameSnapshot.localeCompare(b.subjectNameSnapshot)
      || a.teacherNameSnapshot.localeCompare(b.teacherNameSnapshot),
    )
  }
}
