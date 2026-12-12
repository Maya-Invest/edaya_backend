import assert from 'node:assert/strict'
import { verifyAcademic } from './academic'
import { verifyOnboarding } from './onboarding'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
import { administrationMail, type Mail } from '../bindings/admin-mail'
type Client = ReturnType<typeof createSchoolClient>
type Operator = Client['platformUsers']

const mails: Mail[] = []
export const mail = administrationMail('https://staff.test', async (input) => {
  mails.push(input)
  if (input.destination === 'fault@example.test')
    throw Error('Lost acknowledgement')
  return {
    status:
      input.destination === 'reject@example.test' ? 'rejected' : 'accepted',
  }
})
export async function verifyInvitations(
  { auditor: op, limited }: { auditor: Operator; limited: Operator },
  staff: Client,
  teacher: Client,
  drain: () => Promise<unknown>,
) {
  const q = {
    requestId: 'school-creation-test',
    email: 'SCHOOL@example.test',
    locale: 'fr' as const,
  }
  await assert.rejects(limited.issueCreationInvitation(q), { status: 403 })
  await assert.rejects(limited.listCreationInvitations({}), { status: 403 })
  const [issued, replay] = await Promise.all([
    op.issueCreationInvitation(q),
    op.issueCreationInvitation(q),
  ])
  assert.deepEqual(issued, replay)
  assert.equal(issued.email, 'school@example.test')
  assert.equal(issued.schoolId, null)
  assert.equal(issued.delivery, 'pending')
  assert.equal(
    Date.parse(issued.expiresAt) - Date.parse(issued.createdAt),
    10 * 86400000,
  )
  assert.deepEqual(
    (await op.listCreationInvitations({ search: 'SCHOOL' })).items,
    [issued],
  )
  assert.deepEqual((await op.listCreationInvitations({ offset: 1 })).items, [])
  await assert.rejects(
    op.issueCreationInvitation({ ...q, email: 'other@example.test' }),
    { status: 409 },
  )
  const act = {
    requestId: 'resend',
    id: issued.id,
    revision: issued.revision,
    action: 'resend' as const,
  }
  const resent = await op.actCreationInvitation(act)
  assert.equal(resent.deliveryVersion, 2)
  assert.deepEqual(await op.actCreationInvitation(act), resent)
  await assert.rejects(
    op.actCreationInvitation({ ...act, requestId: 'stale' }),
    { status: 409 },
  )
  const a = staff.authorization
  await assert.rejects(teacher.authorization.listOwnershipTransfers({}), {
    status: 403,
  })
  const old = await a.startOwnershipTransfer({
    ...q,
    email: 'first@example.test',
  })
  const current = await a.startOwnershipTransfer({
    ...q,
    requestId: 'second-owner',
    email: 'next@example.test',
    locale: 'en',
    retainOutgoingStaff: true,
  })
  assert.equal(current.outgoingOwner, current.createdBy)
  assert.equal(current.schoolId, 'eden')
  assert.equal(current.retainOutgoingStaff, true)
  assert.equal(
    Date.parse(current.expiresAt) - Date.parse(current.createdAt),
    5 * 86400000,
  )
  const transfer = () => a.listOwnershipTransfers({}).then((r) => r.items)
  assert.equal(
    (await transfer()).find((r) => r.id === old.id)?.status,
    'revoked',
  )
  await assert.rejects(a.actOwnershipTransfer({ ...act, id: old.id }), {
    status: 409,
  })
  for (const kind of ['reject', 'fault'])
    await op.issueCreationInvitation({
      ...q,
      requestId: kind,
      email: kind + '@example.test',
    })
  await drain()
  await drain()
  assert.equal(mails.length, 4)
  assert.equal(new Set(mails.map((m) => m.invitationId)).size, 4)
  const list = (await op.listCreationInvitations({})).items
  for (const item of list) {
    const expected = item.email.startsWith('reject')
      ? 'failed'
      : item.email.startsWith('fault')
        ? 'uncertain'
        : 'sent'
    assert.equal(item.delivery, expected)
    assert.equal(
      item.deliveryFailure,
      expected === 'failed'
        ? 'DELIVERY_REJECTED'
        : expected === 'uncertain'
          ? 'DELIVERY_UNCERTAIN'
          : null,
    )
    const msg = mails.find((m) => m.destination === item.email)!
    const url = new URL(msg.inviteUrl)
    assert.equal(url.pathname, '/invite/school-creation/link')
    assert.equal(url.search, '')
    assert.equal(url.hash, '#token=' + msg.invitationToken)
    assert.match(msg.invitationToken, /^[A-Za-z0-9_-]{43}$/)
    assert.ok(!JSON.stringify(list).includes(msg.invitationToken))
  }
  const rec = list.find((i) => i.id === issued.id)!
  assert.equal(rec.revision, resent.revision + 2)
  assert.deepEqual(await op.issueCreationInvitation(q), issued)
  const revoke = {
    ...act,
    revision: rec.revision,
    requestId: 'revoke',
    action: 'revoke' as const,
  }
  assert.equal((await op.actCreationInvitation(revoke)).status, 'revoked')
  const ownership = (await transfer()).find((r) => r.id === current.id)!
  assert.equal(ownership.delivery, 'sent')
  assert.equal(
    new URL(mails.find((m) => m.destination === 'next@example.test')!.inviteUrl)
      .pathname,
    '/invite/school-ownership/link',
  )
  const again = await a.actOwnershipTransfer({
    ...act,
    requestId: 'again',
    revision: ownership.revision,
    id: ownership.id,
  })
  assert.equal(
    (
      await a.actOwnershipTransfer({
        ...revoke,
        revision: again.revision,
        id: again.id,
      })
    ).delivery,
    'superseded',
  )
  await drain()
  assert.equal(mails.length, 4)
}
export async function verifyClaims(
  origin: string,
  client: (changes: Record<string, string>) => Client,
  op: Operator,
  staff: Client,
  cookie: string,
  drain: () => Promise<unknown>,
  reference: Parameters<typeof verifyOnboarding>[5],
  academic: Parameters<typeof verifyAcademic>[2],
) {
  const anonymous = client({
    Authorization: '',
    Origin: 'https://staff.test',
    'X-Edaya-Client': 'native',
  }).public
  const signed = client({
    Authorization: '',
    Origin: 'https://staff.test',
    Cookie: cookie,
  }).public
  const proof = (email: string) => ({
    token: mails.find((m) => m.destination === email)!.invitationToken,
  })
  await assert.rejects(
    anonymous.verifyInvitationClaim(proof('school@example.test')),
    { code: 'invalid_invitation' },
  )
  const issue = (email: string) =>
    op.issueCreationInvitation({
      requestId: crypto.randomUUID(),
      email,
      locale: 'en',
    })
  const existing = await issue('test-user@example.com')
  const creator = await issue('creator@example.test')
  const transfer = await staff.authorization.startOwnershipTransfer({
    requestId: crypto.randomUUID(),
    email: 'successor@example.test',
    locale: 'en',
    retainOutgoingStaff: false,
  })
  await drain()
  const link = proof('test-user@example.com')
  const review = await anonymous.verifyInvitationClaim(link)
  assert.equal(review.action, 'sign_in')
  assert.equal(review.maskedContact, 't•••@example.com')
  const confirm = (claim: string) => ({ claim, requestId: crypto.randomUUID() })
  await assert.rejects(
    anonymous.completeInvitationClaim(confirm(review.claim)),
    { code: 'sign_in_required' },
  )
  const matched = await signed.verifyInvitationClaim(link)
  assert.equal(matched.action, 'accept')
  const admit = confirm(matched.claim)
  const result = await signed.completeInvitationClaim(admit)
  assert.deepEqual(result, {
    state: 'accepted',
    kind: 'school-creation',
    creationInvitationId: existing.id,
  })
  assert.deepEqual(await signed.completeInvitationClaim(admit), result)
  const newAccount = proof('creator@example.test')
  const mismatch = await signed.verifyInvitationClaim(newAccount)
  assert.equal(mismatch.action, 'switch_account')
  assert.equal(mismatch.currentAccountMaskedContact, 't•••@example.com')
  await assert.rejects(
    signed.completeInvitationClaim(confirm(mismatch.claim)),
    { code: 'invitation_account_mismatch' },
  )
  const register = await anonymous.verifyInvitationClaim(newAccount)
  assert.equal(register.action, 'register')
  assert.equal(register.schoolName, 'EDaya')
  const request = confirm(register.claim)
  const created = await anonymous.completeInvitationClaim(request)
  assert.ok(created.token)
  assert.equal(created.creationInvitationId, creator.id)
  assert.deepEqual(await anonymous.completeInvitationClaim(request), created)
  const [projection] = (
    await op.listCreationInvitations({ search: 'creator@' })
  ).items
  assert.ok(projection.admittedSubjectId)
  assert.equal(projection.status, 'pending')
  assert.equal(projection.consumedBy, null)
  await verifyOnboarding(
    origin,
    client,
    created.token,
    creator.id,
    existing.id,
    reference,
    op,
  )
  await verifyAcademic(client, existing.id, academic)
  const replacement = await anonymous.verifyInvitationClaim(
    proof(transfer.email),
  )
  assert.equal(replacement.kind, 'school-ownership')
  assert.equal(replacement.schoolName, 'École Eden')
  const handoff = confirm(replacement.claim)
  const next = await anonymous.completeInvitationClaim(handoff)
  assert.equal(next.schoolId, 'eden')
  assert.ok(next.token)
  assert.deepEqual(await anonymous.completeInvitationClaim(handoff), next)
  await assert.rejects(staff.authorization.effectiveGrants(), { status: 403 })
  const response = await fetch(origin + '/auth/edaya/access-token', {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      'X-Edaya-Client': 'native',
      Authorization: 'Bearer ' + next.token,
    },
    body: JSON.stringify({ resource: origin }),
  })
  assert.equal(response.status, 200)
  const { accessToken } = await response.json()
  const auth = { Authorization: 'Bearer ' + accessToken }
  const selected = await client({
    ...auth,
    'X-Actor-Kind': '',
    'X-Actor-Id': '',
    'X-School-Id': '',
  }).authorization.profiles()
  assert.equal(selected.profiles.length, 1)
  assert.equal(selected.profiles[0].kind, 'staff')
  const incoming = client({
    ...auth,
    'X-Actor-Id': selected.profiles[0].actorId,
  })
  const grants = (await incoming.authorization.effectiveGrants()).grants
  assert.ok(grants.length > 40 && grants.every((g) => g.source === 'owner'))
  assert.ok(grants.every((g) => !g.permission.startsWith('PLATFORM_')))
  const accepted = (
    await incoming.authorization.listOwnershipTransfers({})
  ).items.find((r) => r.id === transfer.id)!
  assert.equal(accepted.status, 'consumed')
  assert.equal(accepted.consumedBy, accepted.admittedSubjectId)
  assert.ok(accepted.consumedBy)
  console.log(
    'PASS creation and ownership claims, session mismatch, registration, accepted replay and live owner permissions',
  )
}
