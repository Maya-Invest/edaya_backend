import { z } from 'zod'

import { parseDomain, zodDate } from '../shared/utils'

export enum AccountInvitationKind {
  Staff = 'staff',
  Guardian = 'guardian',
  Teacher = 'teacher',
}

export enum AccountInvitationContactChannel {
  Email = 'email',
  Phone = 'phone',
}

export enum AccountInvitationStatus {
  Pending = 'pending',
  ReissueRequired = 'reissue_required',
  Accepted = 'accepted',
  Revoked = 'revoked',
  Expired = 'expired',
}

export const accountInvitationSchema = z.object({
  id: z.string().trim().min(1, 'id must not be blank'),
  schoolId: z.string().trim().min(1, 'schoolId must not be blank'),
  // Retired student invitations remain readable in school history.
  kind: z.union([z.nativeEnum(AccountInvitationKind), z.literal('student')]),
  targetId: z.string().trim().min(1, 'targetId must not be blank'),
  phoneMethod: z.enum(['sms', 'whatsapp']).optional(),
  contactChannel: z.nativeEnum(AccountInvitationContactChannel),
  contactValue: z.string().trim().min(1, 'contactValue must not be blank'),
  deliveryStatus: z.enum(['queued', 'submitted', 'failed', 'uncertain', 'skipped']).default('queued'),
  tokenHash: z.string().trim().min(1, 'tokenHash must not be blank'),
  status: z.nativeEnum(AccountInvitationStatus).default(AccountInvitationStatus.Pending),
  expiresAt: zodDate(),
  acceptedAt: zodDate().nullable().optional().transform(v => v === null ? undefined : v),
  acceptedSubjectId: z.string().trim().min(1, 'acceptedSubjectId must not be blank').nullable().optional().transform(v => v === null ? undefined : v),
  createdByStaffId: z.string().trim().min(1, 'createdByStaffId must not be blank'),
  createdAt: zodDate().default(() => new Date()),
  lastSentAt: zodDate().nullable().optional().transform(v => v === null ? undefined : v),
})

export type AccountInvitationData = z.infer<typeof accountInvitationSchema>
export type AccountInvitationInput = z.input<typeof accountInvitationSchema>

/** Scoped invitation to link a school actor to an auth account. */
export class AccountInvitation {
  readonly data: AccountInvitationData

  constructor(args: AccountInvitationInput) {
    this.data = parseDomain(accountInvitationSchema, args)
  }

  get id() { return this.data.id }
  get schoolId() { return this.data.schoolId }
  get kind() { return this.data.kind }
  get targetId() { return this.data.targetId }
  get phoneMethod() { return this.data.phoneMethod }
  get contactChannel() { return this.data.contactChannel }
  get contactValue() { return this.data.contactValue }
  get tokenHash() { return this.data.tokenHash }
  get status() { return this.data.status }
  get expiresAt() { return this.data.expiresAt }
  get acceptedAt() { return this.data.acceptedAt }
  get acceptedSubjectId() { return this.data.acceptedSubjectId }
  get createdByStaffId() { return this.data.createdByStaffId }
  get createdAt() { return this.data.createdAt }
  get lastSentAt() { return this.data.lastSentAt }

  isPending(now: Date = new Date()): boolean {
    return this.status === AccountInvitationStatus.Pending && this.expiresAt > now
  }

  copyWith(changes: Partial<AccountInvitationInput>): AccountInvitation {
    return new AccountInvitation({ ...this.data, ...changes })
  }
}

export type PublicAccountInvitationData = Omit<AccountInvitationData, 'tokenHash'>

export function toPublicAccountInvitationData(data: AccountInvitationData): PublicAccountInvitationData {
  const { tokenHash: _tokenHash, ...publicData } = data
  return { ...publicData, contactValue: maskInvitationContact(data.contactValue) }
}

export function toPublicAccountInvitation(invitation: AccountInvitation): PublicAccountInvitationData {
  return toPublicAccountInvitationData(invitation.data)
}

export function maskInvitationContact(value: string): string {
  const at = value.lastIndexOf('@')
  return at > 0 ? `${value[0]}•••${value.slice(at)}` : `•••${value.slice(-4)}`
}
