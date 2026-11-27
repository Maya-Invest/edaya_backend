import { z } from 'zod'
import { parseDomain, zodDate } from '../shared/utils'

export const familyFeedbackCampaignClassSchema = z.object({
  id: z.string().trim().min(1, 'id must not be blank'),
  schoolId: z.string().trim().min(1, 'schoolId must not be blank'),
  campaignId: z.string().trim().min(1, 'campaignId must not be blank'),
  classGroupId: z.string().trim().min(1, 'classGroupId must not be blank'),
  createdAt: zodDate().default(() => new Date()),
})

export type FamilyFeedbackCampaignClassData = z.infer<typeof familyFeedbackCampaignClassSchema>
export type FamilyFeedbackCampaignClassInput = z.input<typeof familyFeedbackCampaignClassSchema>

export function familyFeedbackCampaignClassId(campaignId: string, classGroupId: string): string {
  return `ffcc:${campaignId}:${classGroupId}`
}

export class FamilyFeedbackCampaignClass {
  readonly data: FamilyFeedbackCampaignClassData

  constructor(args: FamilyFeedbackCampaignClassInput) {
    this.data = parseDomain(familyFeedbackCampaignClassSchema, args)
  }

  get id() { return this.data.id }
  get schoolId() { return this.data.schoolId }
  get campaignId() { return this.data.campaignId }
  get classGroupId() { return this.data.classGroupId }
  get createdAt() { return this.data.createdAt }
}
