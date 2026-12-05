import type { PlatformUser, S2sClient } from '@edaya/core'
import { ALL_PLATFORM_PERMISSIONS } from '@edaya/core'
import { createIntegrationSchema, createOperatorSchema, integrationActionSchema, integrationProjectionSchema } from '@edaya/service'
import { z } from 'zod'

export const platformPermissionSchema = z.enum(ALL_PLATFORM_PERMISSIONS)

export const createPlatformUserRequestSchema = createOperatorSchema.openapi('CreatePlatformUserRequest')

export const platformUserResponseSchema = z.object({
  revision: z.number().int().positive(),
  id: z.string(),
  subjectId: z.string(),
  email: z.string().email(),
  permissions: z.array(platformPermissionSchema),
  isActive: z.boolean(),
  createdBySubjectId: z.string(),
  createdAt: z.string().datetime(),
  updatedAt: z.string().datetime(),
}).openapi('PlatformUserResponse')

export const platformMeResponseSchema = z.object({
  kind: z.literal('platform'),
  actorId: z.string(),
  subjectId: z.string(),
  email: z.string().email(),
  permissions: z.array(platformPermissionSchema),
  assuranceLevel: z.enum(['standard', 'verified', 'strong', 'service']),
}).openapi('PlatformMeResponse')

export const createS2sClientRequestSchema = createIntegrationSchema.openapi('CreateS2sClientRequest')
export const s2sClientResponseSchema = integrationProjectionSchema.openapi('S2sClientResponse')

export const createS2sClientResponseSchema = s2sClientResponseSchema.extend({
  apiKey: z.string(),
}).openapi('CreateS2sClientResponse')

export const rotateS2sClientKeyRequestSchema = integrationActionSchema.omit({ id: true }).openapi('RotateS2sClientKeyRequest')

export const rotateS2sClientKeyResponseSchema = z.object({
  apiKey: z.string(),
}).openapi('RotateS2sClientKeyResponse')

export function serializePlatformUser(user: PlatformUser) {
  return {
    id: user.id,
    subjectId: user.subjectId,
    email: user.email,
    permissions: [...user.permissions],
    revision: user.revision,
    isActive: user.isActive,
    createdBySubjectId: user.createdBySubjectId,
    createdAt: user.createdAt.toISOString(),
    updatedAt: user.updatedAt.toISOString(),
  }
}

export function serializeS2sClient(client: S2sClient, now: Date = new Date()) {
  return {
    id: client.id,
    schoolId: client.schoolId,
    clientId: client.clientId,
    accessClass: client.accessClass,
    revision: client.revision,
    actionScopes: client.actionScopes,
    requestCount: client.requestCount,
    failureCount: client.failureCount,
    lastFailureAt: client.lastFailureAt?.toISOString(),
    sparkManaged: client.clientId === 'edaya-spark',
    keyPrefix: client.keyPrefix,
    createdBySubjectId: client.createdBySubjectId,
    createdAt: client.createdAt.toISOString(),
    ...(client.expiresAt ? { expiresAt: client.expiresAt.toISOString() } : {}),
    ...(client.revokedAt ? { revokedAt: client.revokedAt.toISOString() } : {}),
    ...(client.lastUsedAt ? { lastUsedAt: client.lastUsedAt.toISOString() } : {}),
    isActive: client.isActive(now),
  }
}
