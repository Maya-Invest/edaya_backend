import { ALL_PLATFORM_PERMISSIONS, Permission } from '@edaya/core'
import { z } from 'zod'

export const boundedId = z.string().trim().min(1).max(200)
export const revision = z.number().int().nonnegative()
export const commandIdentity = z.object({ requestId: boundedId, revision })
export const pageInput = z.object({ offset: z.number().int().min(0).default(0), limit: z.number().int().min(1).max(100).default(25), search: z.string().trim().max(200).optional() }).strict()
export const reason = z.string().trim().min(3).max(1000)
export const externalChannels = ['email', 'sms', 'whatsapp', 'push'] as const
const channel = z.enum(externalChannels)
export const notificationChoiceSchema = z.object({ enabled: z.array(channel).max(4), preferred: channel.nullable() }).strict()
export const schoolDirectoryQuery = pageInput.extend({ organizationId: boundedId.nullable().optional(), active: z.boolean().optional() })
export const lookupQuery = pageInput.extend({ id: boundedId.optional() })
export const supportListQuery = pageInput.extend({ unresolved: z.boolean().optional() })
const days = z.number().int().min(1).max(30)

export const platformSettingsSchema = z.object({
  profilePhotoMaxBytes: z.number().int().min(262_144).max(8_388_608),
  accountInvitationsEnabled: z.boolean(),
  automaticInvitationsDefault: z.boolean(),
  teacherCodesEnabled: z.boolean(),
  teacherCodesDefault: z.boolean(),
  creationInvitationsEnabled: z.boolean(),
  accountInvitationTtlDays: days,
  creationInvitationTtlDays: days,
  ownershipTransferTtlDays: days,
  sparkEnabled: z.boolean(),
  sparkDefault: z.boolean(),
  notifyEmail: z.boolean().optional(),
  notifySms: z.boolean().optional(),
  notifyWhatsapp: z.boolean().optional(),
  notifyPush: z.boolean().optional(),

}).strict()
export type PlatformSettings = z.infer<typeof platformSettingsSchema>
export const settingsSnapshotSchema = platformSettingsSchema.extend({ revision, initializedAt: z.string().datetime() })
export const updatePlatformSettingsSchema = commandIdentity.extend({ settings: platformSettingsSchema, reason }).strict()
export const schoolPreferencesSchema = z.object({ notifications: notificationChoiceSchema.optional(), automaticInvitations: z.boolean().nullable(), teacherCodes: z.boolean().nullable() }).strict()
export const schoolPolicySchema = schoolPreferencesSchema.extend({ active: z.boolean(), reason: z.string(), spark: z.boolean().nullable(), organizationId: boundedId.nullable() }).strict()
export type SchoolPolicy = z.infer<typeof schoolPolicySchema>
export const effectiveSchoolPolicySchema = z.object({
  schoolId: boundedId,
  revision,
  systemRevision: revision,
  allowedChannels: z.array(channel),
  notifications: notificationChoiceSchema.nullable(),
  active: z.boolean(),
  profilePhotoMaxBytes: z.number().int(),
  accountInvitationsEnabled: z.boolean(),
  automaticInvitations: z.boolean(),
  teacherCodes: z.boolean(),
  accountInvitationTtlDays: days,
  spark: z.boolean(),
  sparkEnforcement: z.literal('blocked'),
})
export type EffectiveSchoolPolicy = z.infer<typeof effectiveSchoolPolicySchema>
export const organizationSchema = z.object({ name: z.string().trim().min(1).max(200), email: z.string().email().max(254).nullable(), phone: z.string().max(50).nullable(), address: z.string().max(1000).nullable(), archived: z.boolean() }).strict()
export type Organization = z.infer<typeof organizationSchema>
export const updateOperatorSchema = commandIdentity.extend({ id: boundedId, permissions: z.array(z.enum(ALL_PLATFORM_PERMISSIONS)).min(1), active: z.boolean(), reason }).strict()
export const createOperatorSchema = z.object({ requestId: boundedId, email: z.string().trim().email().max(254), permissions: z.array(z.enum(ALL_PLATFORM_PERMISSIONS)).min(1) }).strict()
export const updateSchoolPolicySchema = commandIdentity.extend({ schoolId: boundedId, active: z.boolean(), reason, organizationId: boundedId.nullable() }).strict()
export const updateSchoolPreferencesSchema = commandIdentity.extend({ preferences: schoolPreferencesSchema }).strict()
export const saveOrganizationSchema = commandIdentity.extend({ id: boundedId, organization: organizationSchema }).strict()

export const administrativeInvitationSchema = z.object({
  email: z.string().email(),
  locale: z.enum(['en', 'fr']),
  status: z.enum(['pending', 'consumed', 'revoked']),
  tokenHash: z.string(),
  encryptedToken: z.string().nullable(),
  expiresAt: z.string().datetime(),
  createdBy: boundedId,
  admittedSubjectId: boundedId.nullable(),
  consumedBy: boundedId.nullable(),
  schoolId: boundedId.nullable(),
  delivery: z.enum(['pending', 'sent', 'failed', 'uncertain', 'superseded']),
  deliveryVersion: z.number().int().positive(),
  deliveryFailure: z.string().nullable(),
  outgoingOwner: boundedId.nullable(),
  retainOutgoingStaff: z.boolean(),
}).strict()
export type AdministrativeInvitation = z.infer<typeof administrativeInvitationSchema>
export const invitationProjectionSchema = administrativeInvitationSchema.omit({ tokenHash: true, encryptedToken: true }).extend({ id: boundedId, revision, createdAt: z.string().datetime(), expired: z.boolean(), onboardingCompleted: z.boolean() })
export const issueCreationInvitationSchema = z.object({ requestId: boundedId, email: z.string().trim().email().max(254), locale: z.enum(['en', 'fr']).default('fr') }).strict()
export const invitationActionSchema = commandIdentity.extend({ id: boundedId, action: z.enum(['resend', 'revoke']) }).strict()
export const startTransferSchema = issueCreationInvitationSchema.extend({ retainOutgoingStaff: z.boolean().default(false) })
export const redeemAdministrativeInvitationSchema = z.object({ requestId: boundedId, token: z.string().min(30).max(200) }).strict()

export const supportReadActions = ['school.summary', 'school.structure', 'school.onboarding'] as const
export const supportCaseSchema = z.object({
  schoolId: boundedId,
  subject: z.string().trim().min(3).max(200),
  description: z.string().trim().min(3).max(5000),
  assigneeId: boundedId.nullable(),
  priority: z.enum(['normal', 'high', 'urgent']),
  status: z.enum(['open', 'in-progress', 'waiting-for-school', 'resolved', 'closed']),
  createdBy: boundedId,
  replies: z.array(z.object({ id: boundedId, authorId: boundedId, createdAt: z.string().datetime(), text: z.string().trim().min(1).max(5000), internal: z.boolean() }).strict()),
}).strict()
export type SupportCase = z.infer<typeof supportCaseSchema>
export const supportGrantSchema = z.object({ schoolId: boundedId, caseId: boundedId, operatorId: boundedId, actions: z.array(z.enum(supportReadActions)).min(1), status: z.enum(['requested', 'approved', 'revoked']), expiresAt: z.string().datetime(), ownerSubjectId: boundedId, approvedAt: z.string().datetime().nullable() }).strict()
export type SupportGrant = z.infer<typeof supportGrantSchema>
export const administrationSchemas = { 'settings': platformSettingsSchema, 'school': schoolPolicySchema, 'organization': organizationSchema, 'creation-invitation': administrativeInvitationSchema, 'ownership-transfer': administrativeInvitationSchema, 'support-case': supportCaseSchema, 'support-grant': supportGrantSchema } as const
export type AdministrationRecords = { [K in keyof typeof administrationSchemas]: z.infer<(typeof administrationSchemas)[K]> }
export type AdministrationKind = keyof AdministrationRecords
export interface AdministrationRecord<K extends AdministrationKind> { id: string, revision: number, schoolId?: string, createdAt: string, updatedAt: string, data: AdministrationRecords[K] }

export const createSupportCaseSchema = z.object({ requestId: boundedId, schoolId: boundedId, subject: supportCaseSchema.shape.subject, description: supportCaseSchema.shape.description }).strict()
export const updateSupportCaseSchema = commandIdentity.extend({ id: boundedId, assigneeId: boundedId.nullable(), priority: supportCaseSchema.shape.priority, status: supportCaseSchema.shape.status }).strict()
export const replySupportCaseSchema = commandIdentity.extend({ id: boundedId, text: z.string().trim().min(1).max(5000), internal: z.boolean().default(false) }).strict()
export const requestSupportGrantSchema = z.object({ requestId: boundedId, caseId: boundedId, actions: z.array(z.enum(supportReadActions)).min(1), minutes: z.number().int().min(1).max(60) }).strict()
export const decideSupportGrantSchema = commandIdentity.extend({ id: boundedId, decision: z.enum(['approve', 'revoke']) }).strict()
export const readSupportSchema = z.object({ requestId: boundedId, grantId: boundedId, action: z.enum(supportReadActions) }).strict()
export const supportCaseProjectionSchema = supportCaseSchema.extend({ id: boundedId, revision, createdAt: z.string().datetime(), updatedAt: z.string().datetime() })
export const supportGrantProjectionSchema = supportGrantSchema.extend({ id: boundedId, revision, createdAt: z.string().datetime() })

export const accountDiagnosticRequestSchema = z.object({ requestId: boundedId, email: z.string().email().max(254) }).strict()
export const revokeAccountSessionsSchema = z.object({ requestId: boundedId, subjectId: boundedId, reason }).strict()
export const auditQuerySchema = pageInput.extend({ schoolId: boundedId.optional(), actorId: boundedId.optional(), action: boundedId.optional(), outcome: z.enum(['succeeded', 'denied', 'failed']).optional(), from: z.string().datetime().optional(), to: z.string().datetime().optional() }).strict()
export const diagnosticQuerySchema = pageInput.extend({ schoolId: boundedId.optional(), kind: boundedId.optional(), status: boundedId.optional(), failureCode: boundedId.optional(), retryable: z.boolean().optional(), from: z.string().datetime().optional(), to: z.string().datetime().optional() }).strict()
export const retryOperationSchema = z.object({ requestId: boundedId, id: boundedId, schoolId: boundedId, updatedAt: z.string().datetime(), reason }).strict()
export const auditProjectionSchema = z.object({ id: boundedId, actorId: boundedId, schoolId: boundedId.nullable(), action: z.string(), resourceType: z.string(), resourceId: z.string(), reason: z.string().nullable(), outcome: z.string(), createdAt: z.string().datetime() })
export const diagnosticProjectionSchema = z.object({ id: boundedId, schoolId: boundedId.nullable(), kind: z.string(), status: z.string(), attempts: z.number(), failureCode: z.string().nullable(), updatedAt: z.string().datetime(), retryable: z.boolean() })
export const accountDiagnosticProjectionSchema = z.object({ subjectId: boundedId, email: z.string(), status: z.string(), identifiers: z.array(z.object({ kind: z.enum(['email', 'phone']), value: z.string() })), totpEnabled: z.boolean(), activeSessions: z.number(), linkedSchoolIds: z.array(boundedId) }).nullable()
export const metricsProjectionSchema = z.object({ asOf: z.string().datetime(), timeZone: z.literal('UTC'), coverageStart: z.string().nullable(), humanActive7: z.number(), humanActive30: z.number(), machineRequests30: z.number(), schools: z.number(), invitationCohort: z.object({ from: z.string(), to: z.string(), issued: z.number(), converted: z.number(), onboardingCompleted: z.number() }) })
export const organizationProjectionSchema = organizationSchema.extend({ id: boundedId, revision, createdAt: z.string().datetime() })
export const schoolProjectionSchema = z.object({ id: boundedId, name: z.string(), shortName: z.string(), country: z.string().nullable(), city: z.string().nullable(), ownerSubjectId: boundedId.nullable(), createdAt: z.string().datetime(), revision, policy: schoolPolicySchema, effective: effectiveSchoolPolicySchema, onboardingCompleted: z.boolean(), onboardingStep: z.number() })
export const schoolPreferencesProjectionSchema = z.object({ revision, preferences: schoolPreferencesSchema, effective: effectiveSchoolPolicySchema })
export const supportReadProjectionSchema = z.object({ schoolId: boundedId, action: z.enum(supportReadActions), summary: z.object({ name: z.string(), country: z.string().nullable(), city: z.string().nullable() }).nullable(), structure: z.object({ academicYears: z.number(), gradeLevels: z.number(), classGroups: z.number() }).nullable(), onboarding: z.object({ completed: z.boolean(), step: z.number() }).nullable() })
export const createIntegrationSchema = z.object({ requestId: boundedId, schoolId: boundedId, clientId: z.string().regex(/^[a-z0-9][\w.-]{0,63}$/i), accessClass: z.enum(['read', 'write']), actionScopes: z.array(z.nativeEnum(Permission)).min(1), expiresAt: z.string().datetime().nullable() }).strict()
export const updateIntegrationSchema = commandIdentity.extend({ id: boundedId, accessClass: z.enum(['read', 'write']), actionScopes: z.array(z.nativeEnum(Permission)).min(1), expiresAt: z.string().datetime().nullable(), reason }).strict()
export const integrationActionSchema = commandIdentity.extend({ id: boundedId, reason }).strict()
export const integrationProjectionSchema = z.object({ id: boundedId, schoolId: boundedId, clientId: z.string(), accessClass: z.enum(['read', 'write']), actionScopes: z.array(z.nativeEnum(Permission)), revision, keyPrefix: z.string(), createdBySubjectId: boundedId, createdAt: z.string().datetime(), expiresAt: z.string().datetime().optional(), revokedAt: z.string().datetime().optional(), lastUsedAt: z.string().datetime().optional(), requestCount: z.number(), failureCount: z.number(), lastFailureAt: z.string().datetime().optional(), isActive: z.boolean(), sparkManaged: z.boolean() })
