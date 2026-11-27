import type { FamilyFeedbackSeedPort } from './port'
import { defaultFamilyFeedbackTemplateId } from '@edaya/core'
import { demoCiDataset } from '@edaya/fixtures'
import { describe, expect, test } from 'bun:test'
import { seedDevFamilyFeedback } from './workflow'

describe('family feedback seed workflow', () => {
  test('seeds the default template and one multi-class draft campaign idempotently', async () => {
    const templates: Array<{ id: string, isDefault: boolean }> = []
    const campaigns: string[] = []
    const port: FamilyFeedbackSeedPort = {
      listClassGroups: async () => [{ id: 'cg-1' }, { id: 'cg-2' }],
      listTemplates: async () => [...templates],
      createTemplate: async (record) => {
        expect(record.id).toBe(defaultFamilyFeedbackTemplateId(demoCiDataset.schoolId))
        expect(record.questions).toHaveLength(4)
        expect(record.allowComment).toBe(false)
        expect(record.isDefault).toBe(true)
        templates.push({ id: record.id, isDefault: record.isDefault })
      },
      listCampaigns: async () => campaigns.map(id => ({ id, status: 'draft' })),
      createCampaign: async (record) => {
        expect(record.templateId).toBe(defaultFamilyFeedbackTemplateId(demoCiDataset.schoolId))
        expect(record.classGroupIds).toEqual(['cg-1', 'cg-2'])
        expect(record.academicYearId).toBe(demoCiDataset.entities.academicYear?.id)
        expect(record.academicPeriodId).toBe(demoCiDataset.entities.academicPeriods?.[0]?.id)
        campaigns.push(record.id)
      },
    }

    expect(await seedDevFamilyFeedback(port, demoCiDataset)).toEqual({ templates: 1, campaigns: 1 })
    expect(await seedDevFamilyFeedback(port, demoCiDataset)).toEqual({ templates: 0, campaigns: 0 })
    expect(templates).toHaveLength(1)
    expect(campaigns).toHaveLength(1)
  })

  test('still creates the default template when no classes exist yet', async () => {
    const templates: Array<{ id: string, isDefault: boolean }> = []
    const port: FamilyFeedbackSeedPort = {
      listClassGroups: async () => [],
      listTemplates: async () => [...templates],
      createTemplate: async (record) => {
        templates.push({ id: record.id, isDefault: record.isDefault })
      },
      listCampaigns: async () => [],
      createCampaign: async () => {
        throw new Error('must not create a campaign without class groups')
      },
    }

    expect(await seedDevFamilyFeedback(port, demoCiDataset)).toEqual({ templates: 1, campaigns: 0 })
    expect(templates).toHaveLength(1)
  })
})
