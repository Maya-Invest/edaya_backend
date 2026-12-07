import type { FixtureDataset } from '@edaya/fixtures'
import type { FamilyFeedbackSeedPort } from './port'
import {
  DEFAULT_FAMILY_FEEDBACK_TEMPLATE_DESCRIPTION,
  DEFAULT_FAMILY_FEEDBACK_TEMPLATE_TITLE,
  defaultFamilyFeedbackTemplateId,
  defaultFamilyFeedbackTemplateQuestions,
} from '@edaya/core'

export interface DevFamilyFeedbackSeedCounts {
  templates: number
  campaigns: number
}

export async function seedDevFamilyFeedback(
  port: FamilyFeedbackSeedPort,
  dataset: FixtureDataset,
): Promise<DevFamilyFeedbackSeedCounts> {
  const existingTemplates = await port.listTemplates()
  let templateId = existingTemplates.find(t => t.isDefault)?.id ?? existingTemplates[0]?.id
  let templatesCreated = 0

  if (!templateId) {
    templateId = defaultFamilyFeedbackTemplateId(dataset.schoolId)
    await port.createTemplate({
      requestId: `dev-family-feedback-template-seed:${dataset.schoolId}`,
      id: templateId,
      title: DEFAULT_FAMILY_FEEDBACK_TEMPLATE_TITLE,
      description: DEFAULT_FAMILY_FEEDBACK_TEMPLATE_DESCRIPTION,
      questions: defaultFamilyFeedbackTemplateQuestions('fr'),
      allowComment: false,
      isDefault: true,
    })
    templatesCreated = 1
  }

  const existingCampaigns = await port.listCampaigns()
  if (existingCampaigns.length > 0) {
    return { templates: templatesCreated, campaigns: 0 }
  }

  const academicYearId = dataset.entities.academicYear?.id
  if (!academicYearId) {
    return { templates: templatesCreated, campaigns: 0 }
  }

  const classGroups = await port.listClassGroups(academicYearId)
  if (classGroups.length === 0) {
    return { templates: templatesCreated, campaigns: 0 }
  }

  const period = dataset.entities.academicPeriods?.[0]
  const campaignId = `ff-campaign-${dataset.schoolId}`
  await port.createCampaign({
    requestId: `dev-family-feedback-seed:${dataset.schoolId}`,
    id: campaignId,
    title: period ? `Évaluation des familles — ${period.name}` : 'Évaluation des familles',
    academicYearId,
    academicPeriodId: period?.id,
    templateId,
    classGroupIds: classGroups.map(group => group.id),
  })

  return { templates: templatesCreated, campaigns: 1 }
}
