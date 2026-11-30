import type {
  FamilyFeedbackAggregatePayload,
  FamilyFeedbackAnswers,
  FamilyFeedbackCampaignStatus,
  FamilyFeedbackSlot,

  FamilyFeedbackTarget,
  FamilyFeedbackTemplateQuestion,
  FamilyFeedbackTemplateSnapshot,
} from '@edaya/core'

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

export interface ResolvedAudience {
  targets: FamilyFeedbackTarget[]
  slots: FamilyFeedbackSlot[]
  eligibleStudentCount: number
  warnings: FamilyFeedbackAudienceWarning[]
}
