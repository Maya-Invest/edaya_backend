import type { AcceptedTerms } from './terms'

export type IdentifierKind = 'email' | 'phone'
export type OtpChannel = 'email' | 'whatsapp' | 'sms'
export type DeliveryStatus = 'pending' | 'accepted' | 'uncertain' | 'failed' | 'sent' | 'delivered' | 'read'
export interface DeliveryResult {
  status: 'accepted' | 'uncertain' | 'failed'
  messageId?: string
}
export interface DeliveryReceipt {
  id: string
  messageId: string
  destination: string
  status: 'sent' | 'delivered' | 'read' | 'failed'
  timestamp: number
  attemptId?: string
}
export interface RecipientCooldown {
  count: number
  lastSentAt: number
  nextResendAt: number
}
export interface Identifier {
  messagingPrimary?: boolean
  id: string
  kind: IdentifierKind
  value: string
  verifiedAt: number
  recoveryEligible: boolean
}
export interface Account {
  id: string
  status: 'active' | 'disabled' | 'pending_invitation'
  name: string
  securityVersion: number
  identifiers: Identifier[]
  createdAt: number
}
export interface AccountSecurity {
  secret?: string
  lastStep?: number
  recoveryHashes: string[]
}
export interface PrimaryEvidence {
  provider: string
  subject: string
  kind: IdentifierKind
  value: string
}
export interface TeacherScope { teacherId: string, schoolId: string }
export interface AuthSession {
  teacherScope?: TeacherScope
  id: string
  accountId: string
  digest: string
  primaryAt: number
  secondAt?: number
  expiresAt: number
  securityVersion: number
  generation: string
  method: IdentifierKind | 'teacher_code'
}
export interface RegistrationOffer {
  state: 'registration_required'
  challenge: string
  proof: string
  expiresAt: number
  eligible: boolean
}
export interface AuthChallenge {
  registration?: { digest: string, expiresAt: number, evidence: PrimaryEvidence, consumed: boolean }
  terms?: AcceptedTerms
  id: string
  kind: IdentifierKind
  value: string
  channel: OtpChannel
  purpose: 'login' | 'link'
  accountId?: string
  sessionDigest?: string
  createdAt: number
  expiresAt: number
  attempts: number
  consumed: boolean
  recoveryEligible: boolean
  superseded?: boolean
  locale?: 'fr' | 'en'
  nextResendAt?: number
  delivery?: DeliveryStatus
  messageId?: string
}
export interface PendingAuth {
  teacherScope?: TeacherScope
  terms?: AcceptedTerms
  digest: string
  accountId: string
  primaryAt: number
  method: IdentifierKind | 'teacher_code'
  expiresAt: number
  attempts: number
  generation: string
  securityVersion: number
  recoveryEligible: boolean
  enrollmentSecret?: string
  replacing?: boolean
}
export type AuthOutcome = {
  state: 'complete'
  credential: string
  account: Account
  session: AuthSession
} | {
  state: 'totp_required' | 'enrollment_required'
  challenge: string
}
export class AuthError extends Error {
  constructor(readonly code: string, readonly status = 400, readonly details?: Record<string, unknown>) {
    super(code)
    this.name = 'AuthError'
  }
}
export function normalizeIdentifier(kind: IdentifierKind, value: string): string {
  const normalized = kind === 'email' ? value.trim().toLowerCase() : value.trim().replace(/[ ().-]/g, '')
  if (kind === 'email' ? !/^[^\s@]+@[^\s@][^\s.@]*\.[^\s@]+$/.test(normalized) || normalized.length > 254 : !/^\+[1-9]\d{6,14}$/.test(normalized))
    throw new AuthError('invalid_identifier')
  return normalized
}
