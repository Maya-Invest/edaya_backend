import type { AdministrationKind, AdministrationRecord, AdministrationRecords } from './contracts'

export interface PlatformAuditEntry { id: string, actorId: string, schoolId: string | null, action: string, resourceType: string, resourceId: string, reason: string | null, outcome: string, createdAt: string }
export interface PlatformOutboxEntry { id: string, kind: string, version: number, resourceType: string, resourceId: string, attempts: number }
/** Reads are explicit; writes join the caller's AtomicExecution transaction. */
export interface AdministrationStore {
  get: <K extends AdministrationKind>(kind: K, id: string) => Promise<AdministrationRecord<K> | undefined>
  list: <K extends AdministrationKind>(kind: K, input?: { schoolId?: string, offset?: number, limit?: number, search?: string, unresolved?: boolean }) => Promise<AdministrationRecord<K>[]>
  put: <K extends AdministrationKind>(kind: K, id: string, data: AdministrationRecords[K], expectedRevision: number, schoolId?: string) => Promise<AdministrationRecord<K>>
  findInvitation: (hash: string) => Promise<AdministrationRecord<'creation-invitation' | 'ownership-transfer'> | undefined>
  recordFailure: (input: { actorId: string, action: string, outcome: 'denied' | 'failed' }) => Promise<void>
  audit: (input: { schoolId?: string, actorId?: string, action?: string, outcome?: string, from?: string, to?: string, offset: number, limit: number }) => Promise<PlatformAuditEntry[]>
  projectAccountEvent: (input: { id: string, actorId: string, action: string, resourceId: string, reason: string, createdAt: string }) => Promise<void>
  directory: (input: { offset: number, limit: number, search?: string, id?: string, organizationId?: string | null, active?: boolean }) => Promise<{ items: { id: string, name: string, shortName: string, city: string | null, country: string | null }[], total: number, offset: number }>
  attention: (input: { jobs: boolean, support: boolean, schools: boolean }) => Promise<{ jobs: number | null, support: number | null, schools: number | null }>
  diagnostics: (input: { offset: number, limit: number, schoolId?: string, kind?: string, status?: string, failureCode?: string, retryable?: boolean, from?: string, to?: string }) => Promise<{ id: string, schoolId: string | null, kind: string, status: string, attempts: number, failureCode: string | null, updatedAt: string, retryable: boolean }[]>
  retryJob: (id: string, updatedAt: string, schoolId: string) => Promise<void>
  pendingOutbox: (limit: number) => Promise<PlatformOutboxEntry[]>
  markOutbox: (id: string, result: 'completed' | 'uncertain' | 'retry', failureCode?: string) => Promise<void>
  recordIntegrationUsage: (id: string, succeeded: boolean, at: Date) => Promise<void>
  recordUsage: (schoolId: string, actorKind: 'human' | 'machine', at: Date) => Promise<void>
  usage: (at: Date) => Promise<{ coverageStart: string | null, humanActive7: number, humanActive30: number, machineRequests30: number }>
}

export interface AdministrationMailPort {
  /** Provider I/O only after the domain/outbox transaction commits. Never log destination or token. */
  send: (input: { idempotencyKey: string, email: string, locale: 'en' | 'fr', kind: 'creation-invitation' | 'ownership-transfer', token: string, expiresAt: string }) => Promise<'sent' | 'failed' | 'uncertain' | void>
}

export interface AccountAdministrationPort {
  find: (email: string) => Promise<{ subjectId: string, email: string, status: string, identifiers: { kind: 'email' | 'phone', value: string }[], totpEnabled: boolean, activeSessions: number } | undefined>
  /** Account-local receipt, revocation and audit/outbox intent must commit together. */
  revokeSessions: (input: { subjectId: string, operatorId: string, requestId: string, reason: string }) => Promise<{ eventId: string }>
  projectEvents: (accept: AdministrationStore['projectAccountEvent']) => Promise<void>
}
