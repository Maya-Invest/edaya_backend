import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>
type Operator = Client['platformUsers']

export async function support(
  op: Operator,
  limited: Operator,
  staff: Client,
  teacher: Client,
) {
  const school = staff.authorization
  const denied = { status: 403 }
  assert.deepEqual(await school.schoolSupportContext({}), {
    schoolId: 'eden',
    isOwner: true,
    active: true,
  })
  await assert.rejects(teacher.authorization.schoolSupportContext({}), denied)
  await assert.rejects(limited.listSupportCases({}), denied)
  await assert.rejects(limited.listSupportGrants({}), denied)
  const request = {
    requestId: 'case',
    subject: ' Directory ',
    description: 'Verify new term',
  }
  const opened = await school.createSchoolSupportCase(request)
  assert.deepEqual(await school.createSchoolSupportCase(request), opened)
  assert.equal(opened.subject, 'Directory')
  assert.equal(opened.revision, 1)
  assert.equal((await op.getAttention({})).support, 1)
  assert.deepEqual(
    (await op.listSupportCases({ unresolved: true, search: 'DIRECTORY' }))
      .items,
    [opened],
  )
  const id = opened.id
  const ticket = {
    id,
    revision: 1,
    requestId: 'assign',
    priority: 'high' as const,
    status: 'in-progress' as const,
    assigneeId: 'op-auditor',
  }
  await assert.rejects(
    op.updateSupportCase({ ...ticket, assigneeId: 'op-limited' }),
    { status: 409 },
  )
  const assigned = await op.updateSupportCase(ticket)
  assert.equal(assigned.revision, 2)
  await assert.rejects(
    op.updateSupportCase({ ...ticket, requestId: 'stale' }),
    { status: 409 },
  )
  const note = await op.replySupportCase({
    requestId: 'internal',
    revision: 2,
    id,
    internal: true,
    text: 'Operators only',
  })
  assert.equal(note.replies.length, 1)
  assert.deepEqual((await school.schoolSupportCases({})).items[0].replies, [])
  await assert.rejects(
    school.replySchoolSupportCase({
      id,
      requestId: 'forged',
      revision: 3,
      text: 'test',
      internal: true,
    } as any),
    { status: 400 },
  )
  await op.replySupportCase({
    requestId: 'public',
    revision: 3,
    id,
    text: 'Confirm?',
  })
  const reply = await school.replySchoolSupportCase({
    id,
    revision: 4,
    requestId: 'confirm',
    text: 'Confirmed',
  })
  assert.deepEqual(
    reply.replies.map((r) => r.text),
    ['Confirm?', 'Confirmed'],
  )
  assert.equal((await op.listSupportCases({})).items[0].replies.length, 3)
  const access = {
    requestId: 'access',
    caseId: id,
    minutes: 5,
    actions: [
      'school.summary' as const,
      'school.structure' as const,
      'school.onboarding' as const,
      'school.summary' as const,
    ],
  }
  await assert.rejects(limited.requestSupportGrant(access), denied)
  const grant = await op.requestSupportGrant(access)
  assert.equal(grant.status, 'requested')
  assert.equal(grant.actions.length, 3)
  assert.deepEqual((await school.schoolSupportGrants({})).items, [grant])
  const approve = {
    requestId: 'approve',
    decision: 'approve' as const,
    id: grant.id,
    revision: 1,
  }
  const read = {
    requestId: 'view',
    action: 'school.summary' as const,
    grantId: grant.id,
  }
  await assert.rejects(op.readSupport(read), denied)
  await assert.rejects(op.decideSupportGrant(approve), denied)
  await assert.rejects(
    teacher.authorization.decideSchoolSupportGrant(approve),
    denied,
  )
  const granted = await school.decideSchoolSupportGrant(approve)
  assert.equal(granted.status, 'approved')
  assert.deepEqual((await op.listSupportGrants({})).items, [granted])
  assert.deepEqual(await op.readSupport(read), {
    action: 'school.summary',
    schoolId: 'eden',
    summary: { name: 'École Eden', country: 'CI', city: null },
    structure: null,
    onboarding: null,
  })
  await assert.rejects(op.readSupport(read), { status: 409 })
  const structure = await op.readSupport({
    ...read,
    requestId: 'view2',
    action: 'school.structure',
  })
  assert.deepEqual(structure.structure, {
    academicYears: 2,
    gradeLevels: 3,
    classGroups: 3,
  })
  assert.equal(structure.summary, null)
  const owner = await op.readSupport({
    ...read,
    requestId: 'view3',
    action: 'school.onboarding',
  })
  assert.deepEqual(owner.onboarding, { completed: false, step: 1 })
  const revoked = await op.decideSupportGrant({
    requestId: 'withdraw',
    revision: 2,
    id: grant.id,
    decision: 'revoke',
  })
  assert.equal(revoked.status, 'revoked')
  await assert.rejects(op.readSupport(read), denied)
  const narrow = await op.requestSupportGrant({
    ...access,
    requestId: 'narrow',
    actions: ['school.summary'],
  })
  await school.decideSchoolSupportGrant({
    ...approve,
    id: narrow.id,
    requestId: 'narrow-ok',
  })
  await assert.rejects(
    op.readSupport({
      ...read,
      action: 'school.structure',
      grantId: narrow.id,
      requestId: 'narrow-denied',
    }),
    denied,
  )
  const closed = await op.updateSupportCase({
    ...ticket,
    revision: 5,
    status: 'resolved',
    requestId: 'solve',
  })
  assert.equal(closed.revision, 6)
  assert.equal(
    (await op.listSupportCases({ unresolved: true })).items.length,
    0,
  )
  assert.equal((await op.getAttention({})).support, 0)
  assert.ok(
    (await op.listSupportGrants({})).items.every(
      (row) => row.status === 'revoked',
    ),
  )
  await assert.rejects(
    op.readSupport({ ...read, grantId: narrow.id, requestId: 'closed' }),
    denied,
  )
  const next = await op.createSupportCase({
    ...request,
    schoolId: 'eden',
    requestId: 'suspend',
  })
  const last = await op.requestSupportGrant({
    ...access,
    caseId: next.id,
    requestId: 'last',
  })
  await school.decideSchoolSupportGrant({
    ...approve,
    id: last.id,
    requestId: 'temp',
  })
  return async () => {
    assert.equal((await school.schoolSupportContext({})).active, false)
    assert.equal((await school.schoolSupportCases({})).items.length, 2)
    await assert.rejects(
      op.readSupport({ ...read, requestId: 'paused', grantId: last.id }),
      denied,
    )
    assert.ok(
      (await school.schoolSupportGrants({})).items.every(
        (row) => row.status === 'revoked',
      ),
    )
    console.log(
      'PASS scoped support cases, private notes, approval, temporary read projections, withdrawal, case closure and suspension',
    )
  }
}
