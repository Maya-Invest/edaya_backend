import { z } from 'zod'
import { parseDomain, zodDate } from '../shared/utils'
import { familyFeedbackTemplateSnapshotSchema } from './template'

export enum FamilyFeedbackCampaignStatus {
  Draft = 'draft',
  Scheduled = 'scheduled',
  Open = 'open',
  Closed = 'closed',
  Published = 'published',
  Archived = 'archived',
  Cancelled = 'cancelled',
}

export const familyFeedbackCampaignSchema = z.object({
  id: z.string().trim().min(1, 'id must not be blank'),
  schoolId: z.string().trim().min(1, 'schoolId must not be blank'),
  title: z.string().trim().min(1, 'title must not be blank').max(200),
  academicYearId: z.string().trim().min(1, 'academicYearId must not be blank'),
  academicPeriodId: z.string().trim().min(1).nullable().optional().transform(v => v === null ? undefined : v),
  templateId: z.string().trim().min(1, 'templateId must not be blank'),
  templateSnapshot: familyFeedbackTemplateSnapshotSchema.nullable().optional().transform(v => v === null ? undefined : v),
  status: z.nativeEnum(FamilyFeedbackCampaignStatus).default(FamilyFeedbackCampaignStatus.Draft),
  opensAt: zodDate().nullable().optional().transform(v => v === null ? undefined : v),
  closesAt: zodDate().nullable().optional().transform(v => v === null ? undefined : v),
  openedAt: zodDate().nullable().optional().transform(v => v === null ? undefined : v),
  closedAt: zodDate().nullable().optional().transform(v => v === null ? undefined : v),
  cancelledAt: zodDate().nullable().optional().transform(v => v === null ? undefined : v),
  publishedAt: zodDate().nullable().optional().transform(v => v === null ? undefined : v),
  archivedAt: zodDate().nullable().optional().transform(v => v === null ? undefined : v),
  answersPurgedAt: zodDate().nullable().optional().transform(v => v === null ? undefined : v),
  createdAt: zodDate().default(() => new Date()),
  updatedAt: zodDate().default(() => new Date()),
})

export type FamilyFeedbackCampaignData = z.infer<typeof familyFeedbackCampaignSchema>
export type FamilyFeedbackCampaignInput = z.input<typeof familyFeedbackCampaignSchema>

export class FamilyFeedbackCampaign {
  readonly data: FamilyFeedbackCampaignData

  constructor(args: FamilyFeedbackCampaignInput) {
    this.data = parseDomain(familyFeedbackCampaignSchema, args)
  }

  get id() { return this.data.id }
  get schoolId() { return this.data.schoolId }
  get title() { return this.data.title }
  get academicYearId() { return this.data.academicYearId }
  get academicPeriodId() { return this.data.academicPeriodId }
  get templateId() { return this.data.templateId }
  get templateSnapshot() { return this.data.templateSnapshot }
  get status() { return this.data.status }
  get opensAt() { return this.data.opensAt }
  get closesAt() { return this.data.closesAt }
  get openedAt() { return this.data.openedAt }
  get closedAt() { return this.data.closedAt }
  get cancelledAt() { return this.data.cancelledAt }
  get publishedAt() { return this.data.publishedAt }
  get archivedAt() { return this.data.archivedAt }
  get answersPurgedAt() { return this.data.answersPurgedAt }
  get createdAt() { return this.data.createdAt }
  get updatedAt() { return this.data.updatedAt }

  get isMutable() {
    return this.status === FamilyFeedbackCampaignStatus.Draft || this.status === FamilyFeedbackCampaignStatus.Scheduled
  }

  get isCancellable() {
    return this.status === FamilyFeedbackCampaignStatus.Draft
      || this.status === FamilyFeedbackCampaignStatus.Scheduled
      || this.status === FamilyFeedbackCampaignStatus.Open
  }

  get retentionAnchorAt() {
    return this.closedAt ?? this.cancelledAt
  }

  copyWith(changes: Partial<FamilyFeedbackCampaignInput>): FamilyFeedbackCampaign {
    return new FamilyFeedbackCampaign({ ...this.data, ...changes, updatedAt: changes.updatedAt ?? new Date() })
  }
}
