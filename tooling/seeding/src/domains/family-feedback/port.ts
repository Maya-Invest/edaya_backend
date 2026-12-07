export interface FamilyFeedbackClassGroupSeedRecord {
  id: string
}

export interface FamilyFeedbackTemplateSeedRecord {
  id: string
  isDefault: boolean
}

export interface FamilyFeedbackCampaignSeedRecord {
  id: string
  status: string
}

export interface CreateFamilyFeedbackTemplateSeedRecord {
  requestId: string
  id: string
  title: string
  description?: string
  questions: Array<{ id: string, label: string, description?: string, order: number }>
  allowComment: boolean
  isDefault: boolean
}

export interface CreateFamilyFeedbackCampaignSeedRecord {
  requestId: string
  id: string
  title: string
  academicYearId: string
  academicPeriodId?: string
  templateId: string
  classGroupIds: string[]
}

export interface FamilyFeedbackSeedPort {
  listClassGroups: (academicYearId: string) => Promise<FamilyFeedbackClassGroupSeedRecord[]>
  listTemplates: () => Promise<FamilyFeedbackTemplateSeedRecord[]>
  createTemplate: (record: CreateFamilyFeedbackTemplateSeedRecord) => Promise<void>
  listCampaigns: () => Promise<FamilyFeedbackCampaignSeedRecord[]>
  createCampaign: (record: CreateFamilyFeedbackCampaignSeedRecord) => Promise<void>
}
