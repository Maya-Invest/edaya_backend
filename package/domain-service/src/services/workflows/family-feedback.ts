import type {
  AcademicPeriod,
  CommandJson,
  FamilyFeedbackAggregatePayload,
  FamilyFeedbackAnswers,
  FamilyFeedbackLocale,
  FamilyFeedbackTemplateQuestion,
  FamilyFeedbackTemplateSnapshot,
} from '@edaya/core'
import type { BaseSchoolService } from '../base-school-service'
import { AuthorizationError, denyResourceAccess, resolveAuditActorId } from '@edaya/authorization'
import {
  BusinessRuleViolationError,
  FAMILY_FEEDBACK_COMMENT_MAX_CHARS,
  FAMILY_FEEDBACK_FAILURES,
  FAMILY_FEEDBACK_PURGE_WARN_MS,
  FAMILY_FEEDBACK_RETENTION_MS,
  FAMILY_FEEDBACK_THEME_DRAFT_MAX_CHARS,
  FamilyFeedbackCampaign,
  FamilyFeedbackCampaignClass,
  familyFeedbackCampaignClassId,
  FamilyFeedbackCampaignStatus,
  FamilyFeedbackCommentReadAudit,
  familyFeedbackQuestionnaireCopy,
  familyFeedbackReminderTimes,
  FamilyFeedbackResponse,
  FamilyFeedbackSlot,
  familyFeedbackSlotId,
  FamilyFeedbackSlotStatus,
  FamilyFeedbackSnapshot,
  familyFeedbackSnapshotId,
  FamilyFeedbackTarget,
  familyFeedbackTargetId,
  FamilyFeedbackTemplate,
  StudentClassEnrollmentStatus,
  TeacherAssignmentKind,
  TeacherAssignmentStatus,
  validateFamilyFeedbackAnswersForQuestions,
} from '@edaya/core'
import {
  assertFamilyFeedbackManage,
  assertFamilyFeedbackModerateTarget,
  assertFamilyFeedbackPublish,
  assertFamilyFeedbackRead,
  isEvaluatedSubject,
  isFamilyFeedbackSystemActor,
} from '../../capabilities/family-feedback/access'
import { computeTargetAggregates } from '../../capabilities/family-feedback/compute-campaign-aggregates'
import {
  cancelFamilyFeedbackCampaignNotifications,
  notifyFamilyFeedbackOpened,
  notifyFamilyFeedbackPublished,
  notifyFamilyFeedbackPurgeWarning,
  notifyFamilyFeedbackReminder,
  staffIdsWithCampaignManage,
} from '../../capabilities/family-feedback/notifications'
import { requireCurrentGuardianStudentLink } from '../../capabilities/files/profile-photo-access'
import { formatPersonName } from '../../capabilities/notifications/templates/format-notification-variables'
import { groupByKey, loadInBatches } from '../../capabilities/shared/bounded-reads'
import { loadParticipation } from '../../capabilities/subject-enrollment/participation'
import { schoolCommandScope } from '../commands/school-command-scope'
import {
  feedbackSlotState,
  readGuardianFeedbackCampaigns,
  readStaffFeedbackTeacherTargets,
  readTeacherFeedbackResults,
} from '../queries/family-feedback-lists'
import { pickWorkflowRepositories } from '../runtime/workflow-repository-catalog'

function fail(code: string, message: string): never {
  throw new BusinessRuleViolationError(code, message)
}

function campaignLock(campaignId: string, extra: readonly string[] = []) {
  return { lockKeys: [`family-feedback-campaign:${campaignId}`, ...extra] }
}

function templateLock(schoolId: string, templateId: string) {
  return { lockKeys: [`family-feedback-template-school:${schoolId}`, `family-feedback-template:${templateId}`] }
}

function iso(value: Date | undefined): string | undefined {
  return value?.toISOString()
}

export interface CreateFamilyFeedbackTemplateInput {
  requestId: string
  id?: string
  title: string
  description?: string
  questions: Array<{ id: string, label: string, description?: string, order: number }>
  allowComment?: boolean
  isDefault?: boolean
}

export interface UpdateFamilyFeedbackTemplateInput {
  requestId: string
  id: string
  title?: string
  description?: string | null
  questions?: Array<{ id: string, label: string, description?: string, order: number }>
  allowComment?: boolean
  isDefault?: boolean
}

export interface ArchiveFamilyFeedbackTemplateInput {
  requestId: string
  id: string
}

export interface FamilyFeedbackTemplateProjection {
  id: string
  title: string
  description?: string
  questions: FamilyFeedbackTemplateQuestion[]
  allowComment: boolean
  isDefault: boolean
  archivedAt?: string
  createdAt: string
  updatedAt: string
}

export interface CreateFamilyFeedbackCampaignInput {
  requestId: string
  id?: string
  title: string
  academicYearId: string
  academicPeriodId?: string
  templateId: string
  classGroupIds: string[]
  opensAt?: Date
  closesAt?: Date
}

export interface UpdateFamilyFeedbackCampaignInput {
  requestId: string
  id: string
  title?: string
  academicPeriodId?: string | null
  templateId?: string
  classGroupIds?: string[]
  opensAt?: Date | null
  closesAt?: Date | null
}

export interface FamilyFeedbackCampaignIdInput {
  requestId: string
  id: string
}

export interface SubmitFamilyFeedbackResponseInput {
  requestId: string
  campaignId: string
  targetId: string
  studentId: string
  answers: FamilyFeedbackAnswers
  comment?: string
}

export interface SaveFamilyFeedbackThemeDraftInput {
  requestId: string
  campaignId: string
  targetId: string
  themeDraft: string
}

export interface FamilyFeedbackCampaignProjection {
  id: string
  title: string
  status: FamilyFeedbackCampaignStatus
  academicYearId: string
  academicPeriodId?: string
  templateId: string
  templateTitle: string
  allowComment: boolean
  classGroupIds: string[]
  classCount: number
  targetCount: number
  eligibleSlotCount: number
  completedSlotCount: number
  opensAt?: string
  closesAt?: string
  openedAt?: string
  closedAt?: string
  cancelledAt?: string
  publishedAt?: string
  archivedAt?: string
  answersPurgedAt?: string
  createdAt: string
  updatedAt: string
}

export interface FamilyFeedbackTargetProjection {
  id: string
  campaignId: string
  classGroupId: string
  classSubjectId: string
  teacherAssignmentId: string
  teacherId: string
  subjectId: string
  classNameSnapshot: string
  subjectNameSnapshot: string
  teacherNameSnapshot: string
  themeDraft?: string
  eligibleSlotCount: number
  completedSlotCount: number
  commentCount: number
  hasSnapshot: boolean
  canModerate: boolean
}

export interface FamilyFeedbackCampaignDetailProjection extends FamilyFeedbackCampaignProjection {
  templateSnapshot?: FamilyFeedbackTemplateSnapshot
  template?: FamilyFeedbackTemplateProjection
  targets: FamilyFeedbackTargetProjection[]
}

export interface FamilyFeedbackAudienceWarning {
  code: 'UNASSIGNED_CLASS_SUBJECT'
  classGroupId: string
  className: string
  classSubjectId: string
  subjectName: string
}

export interface FamilyFeedbackAudiencePreview {
  campaignId: string
  classCount: number
  targetCount: number
  eligibleStudentCount: number
  eligibleSlotCount: number
  completedSlotCount: number
  warnings: FamilyFeedbackAudienceWarning[]
  blockers: string[]
}

export interface FamilyFeedbackSubmitReceipt {
  campaignId: string
  targetId: string
  slotId: string
  studentId: string
  status: 'completed'
  alreadyCompleted: boolean
}

export interface FamilyFeedbackTargetAggregateView extends FamilyFeedbackAggregatePayload {
  targetId: string
  classGroupId: string
  classSubjectId: string
  teacherId: string
  subjectId: string
  className: string
  subjectName: string
  teacherName: string
}

interface ResolvedAudience {
  targets: FamilyFeedbackTarget[]
  slots: FamilyFeedbackSlot[]
  eligibleStudentCount: number
  warnings: FamilyFeedbackAudienceWarning[]
}

function projectTemplate(template: FamilyFeedbackTemplate): FamilyFeedbackTemplateProjection {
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

export class FamilyFeedbackServiceWorkflow {
  private readonly repositories
  constructor(private readonly baseService: BaseSchoolService) {
    this.repositories = pickWorkflowRepositories('familyFeedback', baseService.repositories)
  }

  private schoolId() {
    return this.baseService.actor.schoolId
  }

  private templates() {
    return this.repositories.familyFeedbackTemplates.forSchool!(this.schoolId())
  }

  private campaigns() {
    return this.repositories.familyFeedbackCampaigns.forSchool!(this.schoolId())
  }

  private campaignClasses() {
    return this.repositories.familyFeedbackCampaignClasses.forSchool!(this.schoolId())
  }

  private targets() {
    return this.repositories.familyFeedbackTargets.forSchool!(this.schoolId())
  }

  private slots() {
    return this.repositories.familyFeedbackSlots.forSchool!(this.schoolId())
  }

  private responses() {
    return this.repositories.familyFeedbackResponses.forSchool!(this.schoolId())
  }

  private snapshots() {
    return this.repositories.familyFeedbackSnapshots.forSchool!(this.schoolId())
  }

  private audit() {
    return this.repositories.familyFeedbackCommentReadAudit.forSchool!(this.schoolId())
  }

  private async requireTemplate(id: string): Promise<FamilyFeedbackTemplate> {
    const template = await this.templates().findById(id)
    if (!template || template.schoolId !== this.schoolId())
      fail(FAMILY_FEEDBACK_FAILURES.NOT_FOUND, 'Family feedback template was not found')
    return template
  }

  private async requireActiveTemplate(id: string): Promise<FamilyFeedbackTemplate> {
    const template = await this.templates().findById(id)
    if (!template || template.schoolId !== this.schoolId() || template.isArchived)
      fail(FAMILY_FEEDBACK_FAILURES.TEMPLATE_INVALID, 'An active family feedback template is required')
    return template
  }

  private async requireCampaign(id: string): Promise<FamilyFeedbackCampaign> {
    const campaign = await this.campaigns().findById(id)
    if (!campaign || campaign.schoolId !== this.schoolId())
      fail(FAMILY_FEEDBACK_FAILURES.NOT_FOUND, 'Family feedback campaign was not found')
    return campaign
  }

  private async requireTarget(campaignId: string, targetId: string): Promise<FamilyFeedbackTarget> {
    const target = await this.targets().findById(targetId)
    if (!target || target.schoolId !== this.schoolId() || target.campaignId !== campaignId)
      fail(FAMILY_FEEDBACK_FAILURES.NOT_FOUND, 'Family feedback target was not found')
    return target
  }

  private async run<Result, Stored extends CommandJson>(options: {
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

  // ---------------------------------------------------------------------------
  // Templates
  // ---------------------------------------------------------------------------

  async createFamilyFeedbackTemplate(input: CreateFamilyFeedbackTemplateInput): Promise<FamilyFeedbackTemplateProjection> {
    const id = input.id ?? crypto.randomUUID()
    const template = await this.run({
      command: 'createFamilyFeedbackTemplate',
      requestId: input.requestId,
      input,
      ...templateLock(this.schoolId(), id),
      authorize: () => assertFamilyFeedbackManage(this.baseService),
      execute: async () => {
        const isDefault = input.isDefault ?? false
        if (isDefault)
          await this.clearDefaultTemplates(id)
        const created = new FamilyFeedbackTemplate({
          id,
          schoolId: this.schoolId(),
          title: input.title,
          description: input.description,
          questions: input.questions,
          allowComment: input.allowComment ?? false,
          isDefault,
        })
        await this.templates().save(created)
        return created
      },
      replay: async stored => this.requireTemplate((stored as { id: string }).id),
      persistResult: result => ({ id: result.id }),
      audit: result => [{ event: 'family-feedback-template.created', resourceType: 'family-feedback-template', resourceId: result.id }],
    })
    return projectTemplate(template)
  }

  async updateFamilyFeedbackTemplate(input: UpdateFamilyFeedbackTemplateInput): Promise<FamilyFeedbackTemplateProjection> {
    const template = await this.run({
      command: 'updateFamilyFeedbackTemplate',
      requestId: input.requestId,
      input,
      ...templateLock(this.schoolId(), input.id),
      authorize: () => assertFamilyFeedbackManage(this.baseService),
      execute: async () => {
        const existing = await this.requireTemplate(input.id)
        if (existing.isArchived)
          fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Archived templates cannot be edited')
        if (input.isDefault === true && !existing.isDefault)
          await this.clearDefaultTemplates(existing.id)
        const updated = existing.copyWith({
          title: input.title ?? existing.title,
          description: input.description === null ? undefined : (input.description ?? existing.description),
          questions: input.questions ?? existing.questions,
          allowComment: input.allowComment ?? existing.allowComment,
          isDefault: input.isDefault ?? existing.isDefault,
        })
        await this.templates().save(updated)
        return updated
      },
      replay: async stored => this.requireTemplate((stored as { id: string }).id),
      persistResult: result => ({ id: result.id }),
      audit: result => [{ event: 'family-feedback-template.updated', resourceType: 'family-feedback-template', resourceId: result.id }],
    })
    return projectTemplate(template)
  }

  async archiveFamilyFeedbackTemplate(input: ArchiveFamilyFeedbackTemplateInput): Promise<FamilyFeedbackTemplateProjection> {
    const template = await this.run({
      command: 'archiveFamilyFeedbackTemplate',
      requestId: input.requestId,
      input,
      ...templateLock(this.schoolId(), input.id),
      authorize: () => assertFamilyFeedbackManage(this.baseService),
      execute: async () => {
        const existing = await this.requireTemplate(input.id)
        if (existing.isArchived)
          fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Template is already archived')
        const linked = await this.campaigns().list({ templateId: existing.id })
        if (linked.some(c => c.status === FamilyFeedbackCampaignStatus.Draft || c.status === FamilyFeedbackCampaignStatus.Scheduled))
          fail(FAMILY_FEEDBACK_FAILURES.TEMPLATE_IN_USE, 'Cannot archive a template referenced by a draft or scheduled campaign')
        const archived = existing.copyWith({ archivedAt: new Date(), isDefault: false })
        await this.templates().save(archived)
        return archived
      },
      replay: async stored => this.requireTemplate((stored as { id: string }).id),
      persistResult: result => ({ id: result.id }),
      audit: result => [{ event: 'family-feedback-template.archived', resourceType: 'family-feedback-template', resourceId: result.id }],
    })
    return projectTemplate(template)
  }

  async listFamilyFeedbackTemplates(input: { includeArchived?: boolean } = {}): Promise<FamilyFeedbackTemplateProjection[]> {
    await assertFamilyFeedbackRead(this.baseService)
    const rows = await this.templates().list({})
    return rows
      .filter(row => input.includeArchived || !row.isArchived)
      .sort((a, b) => Number(b.isDefault) - Number(a.isDefault) || a.title.localeCompare(b.title) || a.id.localeCompare(b.id))
      .map(projectTemplate)
  }

  async getFamilyFeedbackTemplate(input: { id: string }): Promise<FamilyFeedbackTemplateProjection> {
    await assertFamilyFeedbackRead(this.baseService)
    return projectTemplate(await this.requireTemplate(input.id))
  }

  // ---------------------------------------------------------------------------
  // Campaigns
  // ---------------------------------------------------------------------------

  async createFamilyFeedbackCampaign(input: CreateFamilyFeedbackCampaignInput): Promise<FamilyFeedbackCampaignProjection> {
    const id = input.id ?? crypto.randomUUID()
    const campaign = await this.run({
      command: 'createFamilyFeedbackCampaign',
      requestId: input.requestId,
      input,
      ...campaignLock(id),
      authorize: () => assertFamilyFeedbackManage(this.baseService),
      execute: async () => {
        await this.validateYearAndPeriod(input.academicYearId, input.academicPeriodId)
        await this.requireActiveTemplate(input.templateId)
        const classIds = await this.validateClassGroupIds(input.academicYearId, input.classGroupIds)
        const created = new FamilyFeedbackCampaign({
          id,
          schoolId: this.schoolId(),
          title: input.title,
          academicYearId: input.academicYearId,
          academicPeriodId: input.academicPeriodId,
          templateId: input.templateId,
          status: FamilyFeedbackCampaignStatus.Draft,
          opensAt: input.opensAt,
          closesAt: input.closesAt,
        })
        this.assertScheduleWindow(created)
        await this.campaigns().save(created)
        await this.replaceCampaignClasses(created.id, classIds)
        return created
      },
      replay: async stored => this.requireCampaign((stored as { id: string }).id),
      persistResult: result => ({ id: result.id, status: result.status }),
      audit: result => [{ event: 'family-feedback.created', resourceType: 'family-feedback-campaign', resourceId: result.id }],
    })
    return (await this.projectCampaigns([campaign]))[0]!
  }

  async updateFamilyFeedbackCampaign(input: UpdateFamilyFeedbackCampaignInput): Promise<FamilyFeedbackCampaignProjection> {
    const campaign = await this.run({
      command: 'updateFamilyFeedbackCampaign',
      requestId: input.requestId,
      input,
      ...campaignLock(input.id),
      authorize: () => assertFamilyFeedbackManage(this.baseService),
      execute: async () => {
        const existing = await this.requireCampaign(input.id)
        if (!existing.isMutable)
          fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Only draft or scheduled campaigns can be updated')
        const nextPeriodId = input.academicPeriodId === null
          ? undefined
          : (input.academicPeriodId ?? existing.academicPeriodId)
        await this.validateYearAndPeriod(existing.academicYearId, nextPeriodId)
        const nextTemplateId = input.templateId ?? existing.templateId
        await this.requireActiveTemplate(nextTemplateId)
        let validatedClassIds: string[] | undefined
        if (input.classGroupIds !== undefined)
          validatedClassIds = await this.validateClassGroupIds(existing.academicYearId, input.classGroupIds)
        const updated = existing.copyWith({
          title: input.title ?? existing.title,
          academicPeriodId: nextPeriodId,
          templateId: nextTemplateId,
          opensAt: input.opensAt === null ? undefined : (input.opensAt ?? existing.opensAt),
          closesAt: input.closesAt === null ? undefined : (input.closesAt ?? existing.closesAt),
        })
        if (updated.status === FamilyFeedbackCampaignStatus.Scheduled && (!updated.opensAt || !updated.closesAt))
          fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'A scheduled campaign requires opensAt and closesAt')
        this.assertScheduleWindow(updated)
        await this.campaigns().save(updated)
        if (validatedClassIds)
          await this.replaceCampaignClasses(updated.id, validatedClassIds)
        return updated
      },
      replay: async stored => this.requireCampaign((stored as { id: string }).id),
      persistResult: result => ({ id: result.id, status: result.status }),
      audit: result => [{ event: 'family-feedback.updated', resourceType: 'family-feedback-campaign', resourceId: result.id }],
    })
    return (await this.projectCampaigns([campaign]))[0]!
  }

  async scheduleFamilyFeedbackCampaign(input: FamilyFeedbackCampaignIdInput): Promise<FamilyFeedbackCampaignProjection> {
    return this.transition(input, 'scheduleFamilyFeedbackCampaign', 'family-feedback.scheduled', async (existing) => {
      if (existing.status !== FamilyFeedbackCampaignStatus.Draft)
        fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Only drafts can be scheduled')
      if (!existing.opensAt || !existing.closesAt)
        fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'A schedule requires opensAt and closesAt')
      this.assertScheduleWindow(existing)
      await this.requireActiveTemplate(existing.templateId)
      const classes = await this.campaignClasses().list({ campaignId: existing.id })
      if (!classes.length)
        fail(FAMILY_FEEDBACK_FAILURES.CLASSES_REQUIRED, 'Select at least one class before scheduling')
      return existing.copyWith({ status: FamilyFeedbackCampaignStatus.Scheduled })
    })
  }

  async openFamilyFeedbackCampaign(input: FamilyFeedbackCampaignIdInput, asOf = new Date()): Promise<FamilyFeedbackCampaignProjection> {
    return this.transition(input, 'openFamilyFeedbackCampaign', 'family-feedback.opened', async (existing, now) => {
      if (existing.status !== FamilyFeedbackCampaignStatus.Draft && existing.status !== FamilyFeedbackCampaignStatus.Scheduled)
        fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Only draft or scheduled campaigns can open')
      if (existing.closesAt && now >= existing.closesAt)
        fail(FAMILY_FEEDBACK_FAILURES.CLOSED, 'The campaign cutoff has already passed')
      const template = await this.requireActiveTemplate(existing.templateId)
      const classes = await this.campaignClasses().list({ campaignId: existing.id })
      if (!classes.length)
        fail(FAMILY_FEEDBACK_FAILURES.CLASSES_REQUIRED, 'Select at least one class before opening')
      const period = existing.academicPeriodId
        ? await this.repositories.academicPeriods.forSchool!(this.schoolId()).findById(existing.academicPeriodId)
        : undefined
      const audience = await this.resolveAudience(
        existing.id,
        existing.academicYearId,
        period,
        classes.map(c => c.classGroupId),
        now,
      )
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
      const existingTargets = await this.targets().list({ campaignId: opened.id })
      if (!existingTargets.length)
        await this.targets().batchSave(audience.targets)
      const existingSlots = await this.slots().list({ campaignId: opened.id })
      const slotsToNotify = existingSlots.length ? existingSlots : audience.slots
      if (!existingSlots.length)
        await this.slots().batchSave(audience.slots)
      await notifyFamilyFeedbackOpened(this.baseService, opened, slotsToNotify)
      return opened
    }, asOf)
  }

  async closeFamilyFeedbackCampaign(input: FamilyFeedbackCampaignIdInput, asOf = new Date()): Promise<FamilyFeedbackCampaignProjection> {
    return this.transition(input, 'closeFamilyFeedbackCampaign', 'family-feedback.closed', async (existing, now) => {
      if (existing.status !== FamilyFeedbackCampaignStatus.Open)
        fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Only open campaigns can close')
      const closed = existing.copyWith({ status: FamilyFeedbackCampaignStatus.Closed, closedAt: now })
      await cancelFamilyFeedbackCampaignNotifications(this.baseService, closed)
      return closed
    }, asOf)
  }

  async cancelFamilyFeedbackCampaign(input: FamilyFeedbackCampaignIdInput): Promise<FamilyFeedbackCampaignProjection> {
    return this.transition(input, 'cancelFamilyFeedbackCampaign', 'family-feedback.cancelled', async (existing, now) => {
      if (!existing.isCancellable)
        fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'This campaign cannot be cancelled')
      const cancelled = existing.copyWith({ status: FamilyFeedbackCampaignStatus.Cancelled, cancelledAt: now })
      await cancelFamilyFeedbackCampaignNotifications(this.baseService, cancelled)
      return cancelled
    })
  }

  async archiveFamilyFeedbackCampaign(input: FamilyFeedbackCampaignIdInput): Promise<FamilyFeedbackCampaignProjection> {
    return this.transition(input, 'archiveFamilyFeedbackCampaign', 'family-feedback.archived', async (existing, now) => {
      if (existing.status !== FamilyFeedbackCampaignStatus.Published && existing.status !== FamilyFeedbackCampaignStatus.Cancelled)
        fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Only published or cancelled campaigns can be archived')
      return existing.copyWith({ status: FamilyFeedbackCampaignStatus.Archived, archivedAt: now })
    })
  }

  async saveFamilyFeedbackThemeDraft(input: SaveFamilyFeedbackThemeDraftInput): Promise<FamilyFeedbackTargetProjection> {
    const target = await this.run({
      command: 'saveFamilyFeedbackThemeDraft',
      requestId: input.requestId,
      input,
      ...campaignLock(input.campaignId, [`family-feedback-target:${input.targetId}`]),
      authorize: async () => {
        const target = await this.requireTarget(input.campaignId, input.targetId)
        await assertFamilyFeedbackModerateTarget(this.baseService, target)
      },
      execute: async () => {
        const campaign = await this.requireCampaign(input.campaignId)
        if (!campaign.templateSnapshot?.allowComment)
          fail(FAMILY_FEEDBACK_FAILURES.COMMENTS_DISABLED, 'Moderation is disabled when comments are off')
        if (campaign.status !== FamilyFeedbackCampaignStatus.Closed)
          fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Themes can be drafted after close and before publish')
        if (campaign.answersPurgedAt)
          fail(FAMILY_FEEDBACK_FAILURES.PURGED, 'Raw answers have already been deleted')
        const trimmed = input.themeDraft.trim()
        if (!trimmed || trimmed.length > FAMILY_FEEDBACK_THEME_DRAFT_MAX_CHARS)
          fail(FAMILY_FEEDBACK_FAILURES.ANSWER_INVALID, `Theme draft must be between 1 and ${FAMILY_FEEDBACK_THEME_DRAFT_MAX_CHARS} characters`)
        const existingTarget = await this.requireTarget(campaign.id, input.targetId)
        const updated = existingTarget.copyWith({ themeDraft: trimmed })
        await this.targets().save(updated)
        return updated
      },
      replay: async stored => this.requireTarget((stored as { campaignId: string, targetId: string }).campaignId, (stored as { campaignId: string, targetId: string }).targetId),
      persistResult: result => ({ campaignId: result.campaignId, targetId: result.id }),
      audit: result => [{ event: 'family-feedback.theme-drafted', resourceType: 'family-feedback-target', resourceId: result.id }],
    })
    return (await this.projectTargets(input.campaignId, [target]))[0]!
  }

  async publishFamilyFeedbackCampaign(input: FamilyFeedbackCampaignIdInput): Promise<FamilyFeedbackCampaignProjection> {
    const campaign = await this.run({
      command: 'publishFamilyFeedbackCampaign',
      requestId: input.requestId,
      input,
      ...campaignLock(input.id),
      authorize: () => assertFamilyFeedbackPublish(this.baseService),
      execute: async () => {
        const existing = await this.requireCampaign(input.id)
        if (existing.status !== FamilyFeedbackCampaignStatus.Closed)
          fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Only closed campaigns can be published')
        if (existing.answersPurgedAt)
          fail(FAMILY_FEEDBACK_FAILURES.PURGED, 'Raw answers have already been deleted')
        if (!existing.templateSnapshot)
          fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Campaign template snapshot is missing')
        const now = new Date()
        const targets = await this.targets().list({ campaignId: existing.id })
        const publishedByStaffId = this.baseService.actor.kind === 'staff' ? this.baseService.actor.staffMemberId : 'system'
        const snapshots: FamilyFeedbackSnapshot[] = []
        for (const target of targets) {
          const payload = await this.computeAggregatesForTarget(target, existing.templateSnapshot)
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
          await this.snapshots().batchSave(snapshots)
        const published = existing.copyWith({ status: FamilyFeedbackCampaignStatus.Published, publishedAt: now })
        await this.campaigns().save(published)
        await notifyFamilyFeedbackPublished(this.baseService, published, targets)
        return published
      },
      replay: async stored => this.requireCampaign((stored as { id: string }).id),
      persistResult: result => ({ id: result.id, status: result.status }),
      audit: result => [{ event: 'family-feedback.published', resourceType: 'family-feedback-campaign', resourceId: result.id }],
    })
    return (await this.projectCampaigns([campaign]))[0]!
  }

  async submitFamilyFeedbackResponse(input: SubmitFamilyFeedbackResponseInput): Promise<FamilyFeedbackSubmitReceipt> {
    if (this.baseService.actor.kind !== 'guardian')
      denyResourceAccess()
    const guardianId = this.baseService.actor.guardianId
    if (input.comment !== undefined && input.comment.length > FAMILY_FEEDBACK_COMMENT_MAX_CHARS)
      fail(FAMILY_FEEDBACK_FAILURES.ANSWER_INVALID, `Comments are limited to ${FAMILY_FEEDBACK_COMMENT_MAX_CHARS} characters`)
    const comment = input.comment?.trim() ? input.comment.trim() : undefined
    return this.run({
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
        await requireCurrentGuardianStudentLink(this.baseService, guardianId, input.studentId)
      },
      execute: async () => {
        const now = new Date()
        const campaign = await this.requireCampaign(input.campaignId)
        if (campaign.status !== FamilyFeedbackCampaignStatus.Open || (campaign.closesAt && now >= campaign.closesAt))
          fail(FAMILY_FEEDBACK_FAILURES.CLOSED, 'This questionnaire is closed')
        if (!campaign.templateSnapshot)
          fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Campaign template snapshot is missing')
        if (comment && !campaign.templateSnapshot.allowComment)
          fail(FAMILY_FEEDBACK_FAILURES.COMMENTS_DISABLED, 'Comments are disabled for this campaign')
        const validatedAnswers = validateFamilyFeedbackAnswersForQuestions(input.answers, campaign.templateSnapshot.questions)
        if (!validatedAnswers)
          fail(FAMILY_FEEDBACK_FAILURES.ANSWER_INVALID, 'Each template question requires a 1-5 score or cannot_assess')
        const target = await this.requireTarget(campaign.id, input.targetId)
        await this.assertCurrentEnrollment(campaign, target.classGroupId, input.studentId)
        const { guardian } = await requireCurrentGuardianStudentLink(this.baseService, guardianId, input.studentId)
        const slotId = familyFeedbackSlotId(campaign.id, target.id, input.studentId)
        const slot = await this.slots().findById(slotId)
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
        await this.slots().save(completed)
        await this.responses().save(response)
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
        await requireCurrentGuardianStudentLink(this.baseService, guardianId, result.studentId)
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

  // ---------------------------------------------------------------------------
  // Queries
  // ---------------------------------------------------------------------------

  async listFamilyFeedbackCampaigns(input: { academicYearId?: string, status?: FamilyFeedbackCampaignStatus, teacherId?: string } = {}): Promise<FamilyFeedbackCampaignProjection[]> {
    await assertFamilyFeedbackRead(this.baseService)
    let campaigns = await this.campaigns().list({
      ...(input.academicYearId ? { academicYearId: input.academicYearId } : {}),
      ...(input.status ? { status: input.status } : {}),
      $orderBy: [{ field: 'createdAt', direction: 'desc' }],
    })
    if (input.teacherId && campaigns.length) {
      const teacherTargets = await this.targets().list({ teacherId: input.teacherId })
      const campaignIds = new Set(teacherTargets.map(t => t.campaignId))
      campaigns = campaigns.filter(c => campaignIds.has(c.id))
    }
    return this.projectCampaigns(campaigns)
  }

  async getStaffFeedbackCampaigns(input: { academicYearId?: string, campaignId?: string, status?: FamilyFeedbackCampaignStatus, teacherId?: string }) {
    return this.baseService.atomicExecution.execute(async () => {
      await assertFamilyFeedbackRead(this.baseService)
      let campaigns = await this.campaigns().list({
        ...(input.campaignId ? { id: input.campaignId } : {}),
        ...(input.academicYearId ? { academicYearId: input.academicYearId } : {}),
        ...(input.status ? { status: input.status } : {}),
        $orderBy: [{ field: 'createdAt', direction: 'desc' }],
      })
      if (input.teacherId && campaigns.length) {
        const teacherTargets = await this.targets().list({ teacherId: input.teacherId })
        const campaignIds = new Set(teacherTargets.map(t => t.campaignId))
        campaigns = campaigns.filter(c => campaignIds.has(c.id))
      }
      return this.projectCampaigns(campaigns)
    }, { readSnapshot: true })
  }

  async getStaffFeedbackTeacherTargets(input: { teacherId: string, academicYearId?: string }) {
    return readStaffFeedbackTeacherTargets(this.baseService, input)
  }

  async getFamilyFeedbackCampaign(input: { id: string }): Promise<FamilyFeedbackCampaignDetailProjection> {
    await assertFamilyFeedbackRead(this.baseService)
    const campaign = await this.requireCampaign(input.id)
    const [projection] = await this.projectCampaigns([campaign])
    const [template, targets] = await Promise.all([
      this.templates().findById(campaign.templateId),
      this.targets().list({ campaignId: campaign.id }),
    ])
    const projectedTargets = await this.projectTargets(campaign.id, targets)
    return {
      ...projection!,
      templateSnapshot: campaign.templateSnapshot,
      template: template ? projectTemplate(template) : undefined,
      targets: projectedTargets,
    }
  }

  async previewFamilyFeedbackAudience(input: {
    campaignId?: string
    academicYearId?: string
    academicPeriodId?: string
    templateId?: string
    classGroupIds?: string[]
  }): Promise<FamilyFeedbackAudiencePreview> {
    await assertFamilyFeedbackManage(this.baseService)
    const blockers: string[] = []
    let campaign: FamilyFeedbackCampaign | undefined
    let academicYearId = input.academicYearId
    let academicPeriodId = input.academicPeriodId
    let templateId = input.templateId
    let classGroupIds = input.classGroupIds

    if (input.campaignId) {
      campaign = await this.requireCampaign(input.campaignId)
      academicYearId = academicYearId ?? campaign.academicYearId
      academicPeriodId = academicPeriodId ?? campaign.academicPeriodId
      templateId = templateId ?? campaign.templateId
      if (classGroupIds === undefined) {
        const rows = await this.campaignClasses().list({ campaignId: campaign.id })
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

    const template = templateId ? await this.templates().findById(templateId) : undefined
    if (!template || template.schoolId !== this.schoolId() || template.isArchived)
      blockers.push(FAMILY_FEEDBACK_FAILURES.TEMPLATE_INVALID)

    const uniqueClassIds = [...new Set(classGroupIds ?? [])]
    if (!uniqueClassIds.length)
      blockers.push(FAMILY_FEEDBACK_FAILURES.CLASSES_REQUIRED)

    const period = academicPeriodId
      ? await this.repositories.academicPeriods.forSchool!(this.schoolId()).findById(academicPeriodId)
      : undefined
    if (academicPeriodId && (!period || period.academicYearId !== academicYearId))
      blockers.push(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID)

    let validClassIds: string[] = []
    if (uniqueClassIds.length) {
      const classes = await loadInBatches(
        uniqueClassIds,
        ids => this.repositories.classGroups.forSchool!(this.schoolId()).findByIds(ids),
      )
      validClassIds = classes.filter(c => c.schoolId === this.schoolId() && c.academicYearId === academicYearId).map(c => c.id)
      if (validClassIds.length !== uniqueClassIds.length)
        blockers.push(FAMILY_FEEDBACK_FAILURES.CLASSES_REQUIRED)
    }

    if (campaign && campaign.status !== FamilyFeedbackCampaignStatus.Draft && campaign.status !== FamilyFeedbackCampaignStatus.Scheduled) {
      const [targets, slots] = await Promise.all([
        this.targets().list({ campaignId: campaign.id }),
        this.slots().list({ campaignId: campaign.id }),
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
      ? await this.resolveAudience(campaign?.id ?? 'preview', academicYearId, period, validClassIds, new Date())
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

  listGuardianFamilyFeedbackCampaigns(input: { studentId?: string } = {}) {
    return readGuardianFeedbackCampaigns(this.baseService, input.studentId)
  }

  async getGuardianFamilyFeedbackQuestionnaire(input: {
    campaignId: string
    targetId: string
    studentId: string
    locale: FamilyFeedbackLocale
  }) {
    if (this.baseService.actor.kind !== 'guardian')
      denyResourceAccess()
    const guardianId = this.baseService.actor.guardianId
    const campaign = await this.requireCampaign(input.campaignId)
    const target = await this.requireTarget(campaign.id, input.targetId)
    const slot = await this.slots().findById(familyFeedbackSlotId(campaign.id, target.id, input.studentId))
    if (!slot)
      fail(FAMILY_FEEDBACK_FAILURES.ELIGIBILITY_DENIED, 'No questionnaire is available for this student and subject')
    const slotState = await this.guardianSlotState(campaign, target.classGroupId, slot, guardianId)
    const student = await this.repositories.students.forSchool!(this.schoolId()).findById(input.studentId)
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

  async listFamilyFeedbackComments(input: { campaignId: string, targetId: string }) {
    const campaign = await this.requireCampaign(input.campaignId)
    const target = await this.requireTarget(campaign.id, input.targetId)
    await assertFamilyFeedbackModerateTarget(this.baseService, target)
    if (!campaign.templateSnapshot?.allowComment)
      fail(FAMILY_FEEDBACK_FAILURES.COMMENTS_DISABLED, 'Comments are disabled for this campaign')
    if (campaign.answersPurgedAt)
      fail(FAMILY_FEEDBACK_FAILURES.PURGED, 'Raw comments have been deleted')
    const actor = this.baseService.actor
    await this.audit().save(new FamilyFeedbackCommentReadAudit({
      id: crypto.randomUUID(),
      schoolId: campaign.schoolId,
      campaignId: campaign.id,
      targetId: target.id,
      actorId: resolveAuditActorId(actor),
      actorKind: actor.kind,
      subjectId: actor.kind === 'staff' ? actor.subjectId : resolveAuditActorId(actor),
    }))
    const responses = await this.responses().list({ campaignId: campaign.id, targetId: target.id })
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

  async getFamilyFeedbackAggregateReview(input: { campaignId: string, targetId?: string }) {
    await assertFamilyFeedbackRead(this.baseService)
    const campaign = await this.requireCampaign(input.campaignId)
    const targets = input.targetId
      ? [await this.requireTarget(campaign.id, input.targetId)]
      : await this.targets().list({ campaignId: campaign.id })

    const snapshots = await loadInBatches(
      targets.map(t => familyFeedbackSnapshotId(t.id)),
      ids => this.snapshots().findByIds(ids),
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
        : await this.computeAggregatesForTarget(target, campaign.templateSnapshot!)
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

  listTeacherFamilyFeedbackResults(input: { academicYearId?: string } = {}) {
    return readTeacherFeedbackResults(this.baseService, input)
  }

  async getTeacherFamilyFeedbackResult(input: { targetId: string }) {
    if (this.baseService.actor.kind !== 'teacher')
      denyResourceAccess()
    const target = await this.targets().findById(input.targetId)
    if (!target || target.schoolId !== this.schoolId() || target.teacherId !== this.baseService.actor.teacherId)
      denyResourceAccess()
    const campaign = await this.requireCampaign(target.campaignId)
    if (campaign.status !== FamilyFeedbackCampaignStatus.Published)
      denyResourceAccess()
    const snapshot = await this.snapshots().findById(familyFeedbackSnapshotId(target.id))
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

  // ---------------------------------------------------------------------------
  // Cron advancement
  // ---------------------------------------------------------------------------

  async advanceFamilyFeedbackCampaigns(asOf: Date): Promise<{ processed: number, skipped: number }> {
    if (!isFamilyFeedbackSystemActor(this.baseService))
      denyResourceAccess()
    let processed = 0
    let skipped = 0
    const campaigns = await this.campaigns().list({})
    for (const campaign of campaigns) {
      try {
        if (campaign.status === FamilyFeedbackCampaignStatus.Scheduled && campaign.opensAt && campaign.opensAt <= asOf) {
          if (campaign.closesAt && campaign.closesAt <= asOf) {
            skipped += 1
            continue
          }
          await this.openFamilyFeedbackCampaign({ requestId: `family-feedback.open:${campaign.id}`, id: campaign.id }, asOf)
          processed += 1
          continue
        }
        if (campaign.status === FamilyFeedbackCampaignStatus.Open && campaign.closesAt && campaign.closesAt <= asOf) {
          await this.closeFamilyFeedbackCampaign({ requestId: `family-feedback.close:${campaign.id}`, id: campaign.id }, asOf)
          processed += 1
          continue
        }
        if (campaign.status === FamilyFeedbackCampaignStatus.Open && campaign.openedAt && campaign.closesAt) {
          await this.dispatchDueReminders(campaign, asOf)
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
            await this.purgeAnswers(campaign)
            processed += 1
            continue
          }
          if (!campaign.answersPurgedAt && asOf >= warnAt && asOf < cutoff) {
            await notifyFamilyFeedbackPurgeWarning(
              this.baseService,
              campaign,
              cutoff.toISOString().slice(0, 10),
              await staffIdsWithCampaignManage(this.baseService, campaign.academicYearId),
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

  // ---------------------------------------------------------------------------
  // Internal helpers
  // ---------------------------------------------------------------------------

  private async transition(
    input: FamilyFeedbackCampaignIdInput,
    command: string,
    event: string,
    mutate: (existing: FamilyFeedbackCampaign, now: Date) => Promise<FamilyFeedbackCampaign>,
    now = new Date(),
  ): Promise<FamilyFeedbackCampaignProjection> {
    const campaign = await this.run({
      command,
      requestId: input.requestId,
      input: { requestId: input.requestId, id: input.id },
      ...campaignLock(input.id),
      authorize: async () => {
        if (!isFamilyFeedbackSystemActor(this.baseService))
          await assertFamilyFeedbackManage(this.baseService)
      },
      execute: async () => {
        const existing = await this.requireCampaign(input.id)
        const next = await mutate(existing, now)
        await this.campaigns().save(next)
        return next
      },
      replay: async stored => this.requireCampaign((stored as { id: string }).id),
      persistResult: result => ({ id: result.id, status: result.status }),
      audit: result => [{ event, resourceType: 'family-feedback-campaign', resourceId: result.id }],
    })
    return (await this.projectCampaigns([campaign]))[0]!
  }

  private async clearDefaultTemplates(excludeId: string): Promise<void> {
    const existing = await this.templates().list({ isDefault: true })
    for (const row of existing) {
      if (row.id !== excludeId && !row.isArchived)
        await this.templates().save(row.copyWith({ isDefault: false }))
    }
  }

  private async validateYearAndPeriod(academicYearId: string, academicPeriodId?: string): Promise<void> {
    const year = await this.repositories.academicYears.forSchool!(this.schoolId()).findById(academicYearId)
    if (!year || year.schoolId !== this.schoolId())
      fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Academic year was not found')
    if (academicPeriodId) {
      const period = await this.repositories.academicPeriods.forSchool!(this.schoolId()).findById(academicPeriodId)
      if (!period || period.schoolId !== this.schoolId() || period.academicYearId !== academicYearId)
        fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'Academic period must belong to the selected academic year')
    }
  }

  private async validateClassGroupIds(academicYearId: string, rawIds: readonly string[]): Promise<string[]> {
    const uniqueIds = [...new Set(rawIds.map(id => id.trim()).filter(Boolean))]
    if (!uniqueIds.length)
      fail(FAMILY_FEEDBACK_FAILURES.CLASSES_REQUIRED, 'Select at least one class group')
    const groups = await loadInBatches(
      uniqueIds,
      ids => this.repositories.classGroups.forSchool!(this.schoolId()).findByIds(ids),
    )
    const validIds = new Set(
      groups.filter(g => g.schoolId === this.schoolId() && g.academicYearId === academicYearId).map(g => g.id),
    )
    if (validIds.size !== uniqueIds.length)
      fail(FAMILY_FEEDBACK_FAILURES.CLASSES_REQUIRED, 'Every selected class group must belong to the selected academic year')
    return uniqueIds
  }

  private async replaceCampaignClasses(campaignId: string, classGroupIds: readonly string[]): Promise<void> {
    const existing = await this.campaignClasses().list({ campaignId })
    if (existing.length)
      await this.campaignClasses().batchDelete(existing.map(row => row.id))
    const rows = classGroupIds.map(classGroupId => new FamilyFeedbackCampaignClass({
      id: familyFeedbackCampaignClassId(campaignId, classGroupId),
      schoolId: this.schoolId(),
      campaignId,
      classGroupId,
    }))
    if (rows.length)
      await this.campaignClasses().batchSave(rows)
  }

  private async resolveAudience(
    campaignId: string,
    academicYearId: string,
    period: AcademicPeriod | undefined,
    classGroupIds: readonly string[],
    asOf: Date,
  ): Promise<ResolvedAudience> {
    const schoolId = this.schoolId()
    const [classGroups, classSubjects, assignments, participation] = await Promise.all([
      loadInBatches(classGroupIds, ids => this.repositories.classGroups.forSchool!(schoolId).findByIds(ids)),
      loadInBatches(classGroupIds, ids => this.repositories.classSubjects.forSchool!(schoolId).list({ classGroupId: { $in: ids } })),
      this.repositories.teacherAssignments.forSchool!(schoolId).list({
        academicYearId,
        kind: TeacherAssignmentKind.Subject,
        status: TeacherAssignmentStatus.Active,
      }),
      loadParticipation({
        enrollments: this.repositories.enrollments.forSchool!(schoolId),
        subjectEnrollments: this.repositories.subjectEnrollments.forSchool!(schoolId),
      }, classGroupIds),
    ])

    const offeredSubjects = classSubjects.filter(cs => cs.isOffered)
    const offeredById = new Map(offeredSubjects.map(cs => [cs.id, cs]))
    const classById = new Map(classGroups.map(cg => [cg.id, cg]))

    const [subjects, teachers] = await Promise.all([
      loadInBatches(offeredSubjects.map(cs => cs.subjectId), ids => this.repositories.subjects.forSchool!(schoolId).findByIds(ids)),
      loadInBatches(assignments.map(a => a.teacherId), ids => this.repositories.teachers.forSchool!(schoolId).findByIds(ids)),
    ])
    const subjectById = new Map(subjects.map(s => [s.id, s]))
    const activeTeacherById = new Map(teachers.filter(t => t.isActive && t.schoolId === schoolId).map(t => [t.id, t]))

    const assignedClassSubjectIds = new Set<string>()
    const targets: FamilyFeedbackTarget[] = []
    const seenAssignmentIds = new Set<string>()

    for (const assignment of assignments) {
      if (!assignment.classSubjectId || seenAssignmentIds.has(assignment.id))
        continue
      const classSubject = offeredById.get(assignment.classSubjectId)
      if (!classSubject)
        continue
      const teacher = activeTeacherById.get(assignment.teacherId)
      if (!teacher)
        continue
      const classGroup = classById.get(classSubject.classGroupId)
      if (!classGroup)
        continue
      const subject = subjectById.get(classSubject.subjectId)
      seenAssignmentIds.add(assignment.id)
      assignedClassSubjectIds.add(classSubject.id)
      targets.push(new FamilyFeedbackTarget({
        id: familyFeedbackTargetId(campaignId, assignment.id),
        schoolId,
        campaignId,
        classGroupId: classGroup.id,
        classSubjectId: classSubject.id,
        teacherAssignmentId: assignment.id,
        teacherId: teacher.id,
        subjectId: classSubject.subjectId,
        classNameSnapshot: classGroup.name,
        subjectNameSnapshot: subject?.name ?? 'Subject',
        teacherNameSnapshot: formatPersonName(teacher.firstName, teacher.lastName),
      }))
    }

    const warnings: FamilyFeedbackAudienceWarning[] = []
    for (const classSubject of offeredSubjects) {
      if (assignedClassSubjectIds.has(classSubject.id))
        continue
      const classGroup = classById.get(classSubject.classGroupId)
      const subject = subjectById.get(classSubject.subjectId)
      warnings.push({
        code: 'UNASSIGNED_CLASS_SUBJECT',
        classGroupId: classSubject.classGroupId,
        className: classGroup?.name ?? 'Class',
        classSubjectId: classSubject.id,
        subjectName: subject?.name ?? 'Subject',
      })
    }

    // Build subject -> active studentIds respecting student_class_enrollments.status = 'active'
    // AND active student_subject_enrollments for the period or campaign date.
    const activePlacementsByClassSubject = new Map<string, Set<string>>()
    for (const enrollment of participation.enrollments) {
      if (enrollment.deletedAt)
        continue
      const placement = participation.placements.get(enrollment.studentClassEnrollmentId)
      if (!placement || placement.academicYearId !== academicYearId || placement.status !== StudentClassEnrollmentStatus.Active)
        continue
      const activeForSubject = period
        ? enrollment.overlaps(period.startDate, period.endDate)
        : enrollment.effectiveAt(asOf)
      if (!activeForSubject)
        continue
      let studentIds = activePlacementsByClassSubject.get(enrollment.classSubjectId)
      if (!studentIds) {
        studentIds = new Set<string>()
        activePlacementsByClassSubject.set(enrollment.classSubjectId, studentIds)
      }
      studentIds.add(placement.studentId)
    }

    const slots: FamilyFeedbackSlot[] = []
    const eligibleStudents = new Set<string>()
    for (const target of targets) {
      const studentIds = activePlacementsByClassSubject.get(target.classSubjectId)
      if (!studentIds?.size)
        continue
      for (const studentId of [...studentIds].sort()) {
        eligibleStudents.add(studentId)
        slots.push(new FamilyFeedbackSlot({
          id: familyFeedbackSlotId(campaignId, target.id, studentId),
          schoolId,
          campaignId,
          targetId: target.id,
          studentId,
          status: FamilyFeedbackSlotStatus.Open,
        }))
      }
    }

    return {
      targets,
      slots,
      eligibleStudentCount: eligibleStudents.size,
      warnings,
    }
  }

  private async dispatchDueReminders(campaign: FamilyFeedbackCampaign, asOf: Date): Promise<void> {
    if (!campaign.openedAt || !campaign.closesAt)
      return
    const times = familyFeedbackReminderTimes(campaign.openedAt, campaign.closesAt)
    const openSlots = await this.slots().list({ campaignId: campaign.id, status: FamilyFeedbackSlotStatus.Open })
    if (!openSlots.length)
      return
    for (const time of times) {
      if (time.at > asOf)
        continue
      await notifyFamilyFeedbackReminder(this.baseService, campaign, openSlots, time.kind)
    }
  }

  private async purgeAnswers(campaign: FamilyFeedbackCampaign): Promise<void> {
    const responses = await this.responses().list({ campaignId: campaign.id })
    if (responses.length)
      await this.responses().batchDelete(responses.map(response => response.id))
    const slots = await this.slots().list({ campaignId: campaign.id })
    for (const slot of slots) {
      if (slot.completingGuardianId)
        await this.slots().save(slot.copyWith({ completingGuardianId: undefined }))
    }
    await this.campaigns().save(campaign.copyWith({ answersPurgedAt: new Date() }))
  }

  private async computeAggregatesForTarget(target: FamilyFeedbackTarget, templateSnapshot: FamilyFeedbackTemplateSnapshot) {
    return computeTargetAggregates({
      slots: this.slots(),
      responses: this.responses(),
      guardians: this.repositories.guardians.forSchool!(this.schoolId()),
    }, target, templateSnapshot)
  }

  private async guardianSlotState(
    campaign: FamilyFeedbackCampaign,
    classGroupId: string,
    slot: FamilyFeedbackSlot,
    guardianId: string,
  ) {
    if (slot.isCompleted)
      return feedbackSlotState(campaign, slot, guardianId, false)
    try {
      await requireCurrentGuardianStudentLink(this.baseService, guardianId, slot.studentId)
      await this.assertCurrentEnrollment(campaign, classGroupId, slot.studentId)
    }
    catch {
      return 'revoked' as const
    }
    return feedbackSlotState(campaign, slot, guardianId, true)
  }

  private async assertCurrentEnrollment(campaign: FamilyFeedbackCampaign, classGroupId: string, studentId: string): Promise<void> {
    const enrollments = await this.repositories.enrollments.forSchool!(this.schoolId()).list({
      studentId,
      classGroupId,
      academicYearId: campaign.academicYearId,
      status: StudentClassEnrollmentStatus.Active,
    })
    if (!enrollments.length)
      fail(FAMILY_FEEDBACK_FAILURES.ELIGIBILITY_DENIED, 'The student is no longer enrolled in this class')
  }

  private assertScheduleWindow(campaign: FamilyFeedbackCampaign): void {
    if (campaign.opensAt && campaign.closesAt && campaign.closesAt <= campaign.opensAt)
      fail(FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID, 'closesAt must be after opensAt')
  }

  private async projectCampaigns(campaigns: readonly FamilyFeedbackCampaign[]): Promise<FamilyFeedbackCampaignProjection[]> {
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

  private async projectTargets(campaignId: string, targets: readonly FamilyFeedbackTarget[]): Promise<FamilyFeedbackTargetProjection[]> {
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
