import type { S2sClient as Client } from '@edaya/core'
import { randomUUID } from 'node:crypto'
import { BusinessRuleViolationError, Permission, S2sClient } from '@edaya/core'
import { generateS2sApiKey, s2sMayExercise } from './access'
import { AdministrationContext, administrationDenied } from './context'
import { createIntegrationSchema, diagnosticQuerySchema, integrationActionSchema, updateIntegrationSchema } from './contracts'

export function integrationProjection(client: Client) {
  return { id: client.id, schoolId: client.schoolId, clientId: client.clientId, accessClass: client.accessClass, actionScopes: client.actionScopes, revision: client.revision, keyPrefix: client.keyPrefix, createdBySubjectId: client.createdBySubjectId, createdAt: client.createdAt.toISOString(), expiresAt: client.expiresAt?.toISOString(), revokedAt: client.revokedAt?.toISOString(), lastUsedAt: client.lastUsedAt?.toISOString(), requestCount: client.requestCount, failureCount: client.failureCount, lastFailureAt: client.lastFailureAt?.toISOString(), isActive: client.isActive(), sparkManaged: client.clientId.toLowerCase() === 'edaya-spark' }
}
function validateScopes(input: { accessClass: 'read' | 'write', actionScopes: Permission[], expiresAt: string | null }) {
  if (input.actionScopes.some(action => !s2sMayExercise(input.accessClass, action)))
    administrationDenied()
  if (input.expiresAt && Date.parse(input.expiresAt) <= Date.now())
    throw new BusinessRuleViolationError('S2S_EXPIRY_INVALID', 'Choose a future expiration')
}
function assertUnmanagedClient(clientId: string) {
  if (clientId.toLowerCase() === 'edaya-spark')
    throw new BusinessRuleViolationError('SPARK_CREDENTIAL_HANDOFF_BLOCKED', 'Managed Spark credentials require the Spark vault handoff and qualification')
}
export class IntegrationAdministration extends AdministrationContext {
  async list(raw: unknown) {
    await this.authorize(Permission.S2S_CLIENT_READ)
    const input = diagnosticQuerySchema.parse(raw)
    const rows = await this.deps.repositories.s2sClients.list({ ...(input.schoolId ? { schoolId: input.schoolId } : {}), $offset: input.offset, $limit: input.limit, $orderBy: [{ field: 'createdAt', direction: 'desc' }, { field: 'id', direction: 'asc' }] })
    return { items: rows.map(integrationProjection), offset: input.offset }
  }

  private async current(id: string, revision: number) {
    const client = await this.deps.repositories.s2sClients.findById(id)
    if (!client)
      throw new BusinessRuleViolationError('S2S_CLIENT_NOT_FOUND', 'Integration unavailable')
    assertUnmanagedClient(client.clientId)
    if (client.revision !== revision)
      throw new BusinessRuleViolationError('ADMIN_REVISION_CONFLICT', 'Integration changed. Reload before saving.')
    return client
  }

  private secret<I extends { requestId: string }>(input: I, action: string, work: () => Promise<{ client: Client, apiKey: string }>) {
    if (this.actor.kind !== 'platform')
      administrationDenied()
    return this.deps.commands.execute({
      scope: { scope: 'platform', command: action, callerId: this.actor.subjectId, requestId: input.requestId },
      input,
      resultMode: 'secret-display',
      lockKeys: ['platform-users', 'administration:integrations'],
      authorize: async () => { await this.authorize(Permission.S2S_CLIENT_MANAGE) },
      execute: async () => {
        const result = await work()
        return { ...integrationProjection(result.client), apiKey: result.apiKey }
      },
      persistResult: value => ({ id: value.id }),
      replay: async () => { throw new BusinessRuleViolationError('SECRET_ALREADY_DISPLAYED', 'The key was already returned. Rotate it if it was not retained.') },
      audit: value => [{ event: action, resourceType: 'integration', resourceId: value.id, schoolId: value.schoolId }],
    })
  }

  async create(raw: unknown) {
    const input = createIntegrationSchema.parse(raw)
    return this.secret(input, 'platform.integration.create', async () => {
      assertUnmanagedClient(input.clientId)
      validateScopes(input)
      await this.policy.assertActive(input.schoolId)
      if (!await this.deps.repositories.schools.findById(input.schoolId))
        administrationDenied()
      if (await this.deps.repositories.s2sClients.findActiveBySchoolAndClientId(input.schoolId, input.clientId))
        throw new BusinessRuleViolationError('S2S_CLIENT_ID_CONFLICT', 'An active integration already uses this identifier')
      if (this.actor.kind !== 'platform')
        administrationDenied()
      const key = generateS2sApiKey()
      const client = new S2sClient({ ...input, id: randomUUID(), expiresAt: input.expiresAt ? new Date(input.expiresAt) : undefined, actionScopes: [...new Set(input.actionScopes)], keyPrefix: key.prefix, keyHash: key.hash, createdBySubjectId: this.actor.subjectId })
      await this.deps.repositories.s2sClients.save(client)
      return { client, apiKey: key.plaintext }
    })
  }

  async update(raw: unknown) {
    const input = updateIntegrationSchema.parse(raw)
    return this.execute(input, 'platform.integration.update', { type: 'integration', id: input.id, reason: input.reason }, () => this.authorize(Permission.S2S_CLIENT_MANAGE), async () => {
      validateScopes(input)
      const current = await this.current(input.id, input.revision)
      if (current.revokedAt)
        throw new BusinessRuleViolationError('S2S_CLIENT_REVOKED', 'Revoked keys cannot be reactivated')
      const client = new S2sClient({ ...current.data, accessClass: input.accessClass, actionScopes: [...new Set(input.actionScopes)], expiresAt: input.expiresAt ? new Date(input.expiresAt) : undefined, revision: current.revision + 1 })
      await this.deps.repositories.s2sClients.save(client)
      return integrationProjection(client)
    }, { lockKeys: ['administration:integrations'], auditResource: value => ({ id: value.id, schoolId: value.schoolId }) })
  }

  async revoke(raw: unknown) {
    const input = integrationActionSchema.parse(raw)
    return this.execute(input, 'platform.integration.revoke', { type: 'integration', id: input.id, reason: input.reason }, () => this.authorize(Permission.S2S_CLIENT_MANAGE), async () => {
      const current = await this.current(input.id, input.revision)
      const client = new S2sClient({ ...current.data, revokedAt: current.revokedAt ?? new Date(), revision: current.revision + 1 })
      await this.deps.repositories.s2sClients.save(client)
      return integrationProjection(client)
    }, { lockKeys: ['administration:integrations'], auditResource: value => ({ id: value.id, schoolId: value.schoolId }) })
  }

  async rotate(raw: unknown) {
    const input = integrationActionSchema.parse(raw)
    return this.secret(input, 'platform.integration.rotate', async () => {
      const current = await this.current(input.id, input.revision)
      if (!current.isActive())
        throw new BusinessRuleViolationError('S2S_CLIENT_INACTIVE', 'Only an active integration can rotate its key')
      const key = generateS2sApiKey()
      const client = new S2sClient({ ...current.data, revision: current.revision + 1, keyPrefix: key.prefix, keyHash: key.hash })
      await this.deps.repositories.s2sClients.save(client)
      return { client, apiKey: key.plaintext }
    })
  }
}
