import type { TermsAcceptanceInput } from '@edaya/account'
import type { InvitationSecurity } from '@edaya/service'
import type { IdentityRuntime } from './runtime'
import type { ApiSchoolApplication } from '@/lib/school-api/application'
import { randomUUID } from 'node:crypto'
import { AuthError } from '@edaya/account'
import { maskInvitationContact } from '@edaya/core'
import { z } from 'zod'

const sealedClaim = z.object({ id: z.string(), redemptionId: z.string().uuid(), expiresAt: z.number(), register: z.boolean() })
const invalid = () => new AuthError('invalid_invitation', 400)
type Accounts = IdentityRuntime['accounts']
interface ClaimContext {
  identity: IdentityRuntime
  session?: Awaited<ReturnType<Accounts['getSession']>>
  security: InvitationSecurity
  school: Pick<ApiSchoolApplication, 'reviewInvitationClaim' | 'redeemInvitationClaim'>
}

export async function reviewInvitation({ identity, session, security, school }: ClaimContext, token: string, ip: string) {
  const trimmed = token.trim()
  const digest = trimmed ? security.digest(trimmed) : undefined
  await identity.accounts.allowInvitationVerification(digest ? digest.slice(0, 24) : 'invalid', ip)
  const invitation = digest && await school.reviewInvitationClaim(digest)
  if (!invitation)
    throw invalid()
  if (invitation.kind !== 'school-creation' && invitation.kind !== 'school-ownership' && invitation.acceptedSubjectId && !await identity.accounts.hasPreparedInvitationSubject(invitation.channel, invitation.value, invitation.acceptedSubjectId))
    throw invalid()
  const exists = await identity.accounts.invitationAccountExists(invitation.channel, invitation.value)
  const matches = session?.account.identifiers.some(i => i.kind === invitation.channel && i.value === invitation.value)
  const expiresAt = Math.min(Date.now() + 15 * 60000, invitation.expiresAt)
  const claim = security.seal('invitation-claim', JSON.stringify({ id: invitation.id, redemptionId: randomUUID(), expiresAt, register: !exists }))
  const action = session ? matches ? 'accept' : 'switch_account' : exists ? 'sign_in' : 'register'
  const currentIdentifier = session && !matches
    ? (session.account.identifiers.find(i => i.messagingPrimary) ?? session.account.identifiers[0])
    : undefined
  const currentAccountMaskedContact = currentIdentifier ? maskInvitationContact(currentIdentifier.value) : undefined
  return {
    claim,
    expiresAt,
    schoolName: invitation.schoolName,
    maskedContact: invitation.maskedContact,
    kind: invitation.kind,
    action,
    ...(currentAccountMaskedContact ? { currentAccountMaskedContact } : {}),
  } as const
}

export async function completeInvitation({ identity, session, security, school }: ClaimContext, input: { claim: string, requestId: string, termsAcceptance?: TermsAcceptanceInput, authenticatorCode?: string }) {
  let claim: z.infer<typeof sealedClaim>
  try {
    claim = sealedClaim.parse(JSON.parse(security.open('invitation-claim', input.claim)))
  }
  catch { throw invalid() }
  if (claim.expiresAt <= Date.now())
    throw invalid()
  const evidence = { invitationId: claim.id, redemptionId: claim.redemptionId, requestId: input.requestId }
  let secret: string | undefined
  const redemption = await school.redeemInvitationClaim(claim.id, input.requestId, async (current, privileged) => {
    const requiresMfa = identity.env.REQUIRE_PRIVILEGED_TOTP === true && privileged
    if (session) {
      if (!session.account.identifiers.some(i => i.kind === current.contactChannel && i.value === current.contactValue))
        throw new AuthError('invitation_account_mismatch', 403)
      if (requiresMfa && !session.session.secondAt)
        throw new AuthError('authenticator_required', 403)
      return session.account.id
    }
    if (!claim.register)
      throw new AuthError('sign_in_required', 401)
    if (current.acceptedSubjectId && !await identity.accounts.hasPreparedInvitationSubject(current.contactChannel, current.contactValue, current.acceptedSubjectId))
      return current.acceptedSubjectId // finishInvitation permits only the original completed request.
    const prepared = await identity.accounts.prepareInvitation({ ...evidence, expiresAt: claim.expiresAt, kind: current.contactChannel, value: current.contactValue, requiresMfa }, input.termsAcceptance, input.authenticatorCode)
    if (prepared.state === 'enrollment_required') {
      secret = prepared.secret
      return undefined
    }
    return prepared.accountId
  })
  if (!redemption)
    throw invalid()
  const { subjectId, kind, schoolId, creationInvitationId } = redemption
  if (!subjectId)
    return { body: { state: 'enrollment_required', kind, schoolId, creationInvitationId, secret } } as const
  if (session) {
    const recoveryCodes = claim.register ? await identity.accounts.invitationRecoveryCodesForSession(claim.redemptionId, input.requestId, session.session) : undefined
    return { body: { state: 'accepted', kind, schoolId, creationInvitationId, recoveryCodes } } as const
  }
  const created = await identity.accounts.finishInvitation(evidence, subjectId)
  return { body: { state: 'accepted', kind, schoolId, creationInvitationId, recoveryCodes: created.recoveryCodes }, created } as const
}
