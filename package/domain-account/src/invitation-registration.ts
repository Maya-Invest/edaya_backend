import type { Account, AuthSession, IdentifierKind } from './model'
import type { AcceptedTerms } from './terms'

/** Durable Identity checkpoint. Only the original short-lived claim can resume it. */
export interface InvitationRegistration {
  invitationId?: string // Older checkpoints predate the explicit invitation binding.
  requestId: string
  accountId: string
  kind: IdentifierKind
  value: string
  terms?: AcceptedTerms
  enrollmentSecret?: string
  enrollmentStep?: number
  secondAt?: number
  recoveryCodes?: string
  prepared?: boolean
  credential?: string
  expiresAt: number
}

export interface InvitationEvidence {
  invitationId: string
  redemptionId: string
  requestId: string
  kind: IdentifierKind
  value: string
  expiresAt: number
  requiresMfa: boolean
}

export type InvitationPreparation
  = | { state: 'prepared', accountId: string }
    | { state: 'enrollment_required', secret: string }
export interface InvitationSession { account: Account, session: AuthSession, credential: string, recoveryCodes?: string[] }
