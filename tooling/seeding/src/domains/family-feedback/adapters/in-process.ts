import type { SeedApplication } from '../../../support/types'
import type { FamilyFeedbackSeedPort } from '../port'
import { createInProcessSeedService } from '../../../support/in-process-seed-service'
import { withSeedPortError } from '../../../support/seed-port-error'

export function createInProcessFamilyFeedbackSeedPort(
  application: SeedApplication,
): FamilyFeedbackSeedPort {
  const service = createInProcessSeedService(application, 'dev-family-feedback-seed')

  return {
    listClassGroups: academicYearId => withSeedPortError('familyFeedback.listClassGroups', async () => {
      const rows = await service.baseService.entities.classGroups.list({ academicYearId })
      return rows.map(row => ({ id: row.id }))
    }),
    listTemplates: () => withSeedPortError('familyFeedback.listTemplates', async () => {
      const rows = await service.familyFeedbackWorkflow.listFamilyFeedbackTemplates()
      return rows.map(row => ({ id: row.id, isDefault: row.isDefault }))
    }),
    createTemplate: record => withSeedPortError('familyFeedback.createTemplate', async () => {
      await service.familyFeedbackWorkflow.createFamilyFeedbackTemplate(record)
    }),
    listCampaigns: () => withSeedPortError('familyFeedback.listCampaigns', async () => {
      const rows = await service.familyFeedbackWorkflow.listFamilyFeedbackCampaigns()
      return rows.map(row => ({ id: row.id, status: row.status }))
    }),
    createCampaign: record => withSeedPortError('familyFeedback.createCampaign', async () => {
      await service.familyFeedbackWorkflow.createFamilyFeedbackCampaign(record)
    }),
  }
}
