import type { HttpSeedClient } from '../../../transport/http/client'
import type { CoreHttpRequestOptions } from '../../../transport/http/core-entity'
import type { FamilyFeedbackSeedPort } from '../port'
import { withSeedPortError } from '../../../support/seed-port-error'
import { postCoreCommand, postCoreQuery, postEntityList } from '../../../transport/http/core-entity'

export interface CreateHttpFamilyFeedbackSeedPortOptions {
  client: HttpSeedClient
  serviceAccountApiKey?: string
}

function asRecordList(value: unknown): Record<string, unknown>[] {
  if (Array.isArray(value)) {
    return value.filter((entry): entry is Record<string, unknown> => Boolean(entry) && typeof entry === 'object')
  }
  return []
}

function recordString(row: Record<string, unknown>, key: string): string | undefined {
  const value = row[key]
  return typeof value === 'string' ? value : undefined
}

export function createHttpFamilyFeedbackSeedPort(
  options: CreateHttpFamilyFeedbackSeedPortOptions,
): FamilyFeedbackSeedPort {
  const requestOptions: CoreHttpRequestOptions = {
    client: options.client,
    serviceAccountApiKey: options.serviceAccountApiKey,
    requestId: 'http-family-feedback-seed',
  }

  return {
    listClassGroups: academicYearId => withSeedPortError('familyFeedback.listClassGroups', async () => {
      const rows = await postEntityList(requestOptions, 'classGroups', { academicYearId })
      return asRecordList(rows).flatMap((row) => {
        const id = recordString(row, 'id')
        return id ? [{ id }] : []
      })
    }),
    listTemplates: () => withSeedPortError('familyFeedback.listTemplates', async () => {
      const rows = await postCoreQuery(requestOptions, 'listFamilyFeedbackTemplates', {})
      return asRecordList(rows).flatMap((row) => {
        const id = recordString(row, 'id')
        return id ? [{ id, isDefault: Boolean((row as { isDefault?: unknown }).isDefault) }] : []
      })
    }),
    createTemplate: record => withSeedPortError('familyFeedback.createTemplate', async () => {
      await postCoreCommand(requestOptions, 'createFamilyFeedbackTemplate', record)
    }),
    listCampaigns: () => withSeedPortError('familyFeedback.listCampaigns', async () => {
      const rows = await postCoreQuery(requestOptions, 'listFamilyFeedbackCampaigns', {})
      return asRecordList(rows).flatMap((row) => {
        const id = recordString(row, 'id')
        if (!id) {
          return []
        }
        return [{ id, status: recordString(row, 'status') ?? 'draft' }]
      })
    }),
    createCampaign: record => withSeedPortError('familyFeedback.createCampaign', async () => {
      await postCoreCommand(requestOptions, 'createFamilyFeedbackCampaign', record)
    }),
  }
}
