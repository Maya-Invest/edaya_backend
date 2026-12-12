import assert from 'node:assert/strict'
import { profileMail, type ProfileInvitation } from '../bindings/profile-mail'
import { parent } from './registration'
import { employee } from './staff-management'
import { teacherInput } from './teachers'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>
const delivery: (ProfileInvitation & { inviteUrl: string })[] = []
export const profileDelivery = profileMail(
  'https://staff.test',
  async (input) => {
    delivery.push(input)
    return 'accepted'
  },
)
export async function verifyProfileInvites(
  staff: Client,
  teacher: Client,
  client: (headers: Record<string, string>) => Client,
  credential: string,
  acceptMobile: (id: string) => Promise<void>,
  drain: () => Promise<unknown>,
) {
  const { commands, entities, queries } = staff
  const invitations = entities.accountInvitations
  assert.deepEqual(
    await queries.getInvitationPhoneOptions({ destination: '+2250102030405' }),
    { email: true, methods: [] },
  )
  assert.deepEqual(await queries.getSchoolMessagingMethods({}), {
    business: [],
    invitation: [],
  })
  const contact = 'native@example.com'
  const input = {
    ...parent,
    id: 'guardian-offer',
    schoolId: 'eden',
    email: contact,
    sendAccountInvitation: true,
    hasAccess: true,
  }
  const g = await commands.registerGuardian(input)
  assert.deepEqual(await commands.registerGuardian(input), g)
  const filter = { kind: 'guardian' as const, targetId: g.id }
  const items = await invitations.list({
    ...filter,
    status: 'pending',
    $limit: 1,
  })
  assert.equal(items.length, 1)
  const first = items[0]
  assert.equal(first.deliveryStatus, 'queued')
  assert.equal(first.contactValue, 'n•••@example.com')
  assert.ok(!JSON.stringify(first).includes(contact))
  assert.deepEqual(await invitations.get(first.id), first)
  assert.deepEqual(await invitations.one(filter), first)
  assert.deepEqual(await invitations.count(filter), { count: 1 })
  await assert.rejects(teacher.entities.accountInvitations.list(filter), {
    status: 403,
  })
  const replacement = await commands.resendAccountInvitation({
    invitationId: first.id,
  })
  assert.notEqual(replacement.invitation.id, first.id)
  assert.equal((await invitations.get(first.id)).status, 'revoked')
  await assert.rejects(
    commands.resendAccountInvitation({ invitationId: first.id }),
    { code: 'INVITATION_STALE_TRANSITION' },
  )
  const receipt = await commands.revokeAccountInvitation({
    invitationId: replacement.invitation.id,
  })
  assert.equal(receipt.status, 'revoked')
  assert.deepEqual(
    await commands.revokeAccountInvitation({ invitationId: receipt.id }),
    receipt,
  )
  const offered = await commands.sendAccountInvitation({
    ...filter,
    contactValue: contact.toUpperCase(),
  })
  assert.equal(offered.invitation.contactValue, first.contactValue)
  const hidden = client({
    'X-School-Id': '',
    'X-Actor-Id': '',
    'X-Actor-Kind': '',
  })
  const guardian = client({
    'X-School-Id': '',
    'X-Actor-Id': '',
    'X-Actor-Kind': '',
    Authorization: 'Bearer ' + credential,
  })
  const id = { invitationId: offered.invitation.id }
  assert.deepEqual(await hidden.public.listMyInvitations(), { invitations: [] })
  await assert.rejects(hidden.public.acceptMyInvitation(id), { status: 404 })
  const before = await guardian.public.listMyInvitations()
  assert.equal(before.invitations.length, 1)
  assert.equal(before.invitations[0].id, id.invitationId)
  assert.equal(before.invitations[0].inviteeName, 'Jo Key')
  const staffInput = {
    ...employee,
    schoolId: 'eden',
    email: 'new-staff@example.test',
    sendAccountInvitation: true,
  }
  const m = await commands.registerStaffMember(staffInput)
  const t = await commands.registerTeacher({
    ...teacherInput,
    schoolId: 'eden',
  })
  const offer = await commands.sendAccountInvitation({
    kind: 'teacher',
    targetId: t.id,
    contactValue: 'new-teacher@example.test',
  })
  await drain()
  await drain()
  assert.equal(delivery.length, 3)
  assert.equal(
    (await invitations.get(id.invitationId)).deliveryStatus,
    'submitted',
  )
  await acceptMobile(id.invitationId)
  const linked = await guardian.public.acceptMyInvitation(id)
  assert.equal(linked.kind, 'guardian')
  assert.equal(linked.entity.id, g.id)
  assert.ok(linked.entity.subjectId)
  assert.deepEqual(await guardian.public.acceptMyInvitation(id), linked)
  assert.deepEqual(await guardian.public.listMyInvitations(), {
    invitations: [],
  })
  assert.equal(
    (await invitations.get(id.invitationId)).acceptedSubjectId,
    linked.entity.subjectId,
  )
  await assert.rejects(commands.revokeAccountInvitation(id), {
    code: 'INVITATION_ALREADY_ACCEPTED',
  })
  await assert.rejects(
    commands.sendAccountInvitation({ ...filter, contactValue: contact }),
    { code: 'ACTOR_ALREADY_LINKED' },
  )
  const anonymous = client({
    Authorization: '',
    Origin: 'https://staff.test',
    'X-Edaya-Client': 'native',
  }).public
  for (const row of delivery) {
    assert.equal(
      new URL(row.inviteUrl).pathname,
      '/invite/' + row.actorKind + '/' + row.token,
    )
    if (row.actorKind === 'guardian') continue
    const review = await anonymous.verifyInvitationClaim({ token: row.token })
    assert.equal(review.kind, row.actorKind)
    assert.equal(review.action, 'register')
    const accept = { claim: review.claim, requestId: crypto.randomUUID() }
    const result = await anonymous.completeInvitationClaim(accept)
    assert.equal(result.schoolId, 'eden')
    assert.ok(result.token)
    assert.deepEqual(await anonymous.completeInvitationClaim(accept), result)
    assert.equal((await invitations.get(row.invitationId)).status, 'accepted')
  }
  assert.ok((await entities.teachers.get(t.id)).subjectId)
  assert.ok((await entities.staffMembers.get(m.id)).subjectId)
  assert.equal((await invitations.get(offer.invitation.id)).status, 'accepted')
  console.log(
    'PASS profile invitation registration, masking, replacement, delivery, verified Guardian inbox and Staff and Teacher claims',
  )
}
