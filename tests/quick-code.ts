import assert from 'node:assert/strict'
import { quickCodeExpiries } from '../../edaya_backend/apps/api/src/identity/quick-code-expiry'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
export async function verifyQuickCode(
  staff: ReturnType<typeof createSchoolClient>,
  school: any,
  codes: string[],
  origin: string,
) {
  const teacher = { teacherId: 'teacher-id' }
  const before = await staff.authorization.teacherQuickCodeOptions(teacher)
  const { contacts, expiries } = before
  assert.equal(before.active, null)
  assert.equal(contacts.length, 1)
  assert.equal(contacts[0].hint, 'n***@example.com')
  assert.equal(contacts[0].channel, 'email')
  const dates = (e: any) => ({
    ...e,
    startDate: new Date(e.startDate),
    endDate: new Date(e.endDate),
  })
  const issuedAt = expiries.week! - 7 * 86400000
  assert.ok(Math.abs(issuedAt - Date.now()) < 60000)
  assert.deepEqual(
    expiries,
    quickCodeExpiries(
      issuedAt,
      school.school.timeZone,
      school.years.map(dates),
      school.periods.map(dates),
    ),
  )
  const issue = {
    identifierId: contacts[0].id,
    requestId: crypto.randomUUID(),
    expiry: 'week' as const,
  }
  const result = await staff.authorization.issueTeacherQuickCode(teacher, issue)
  assert.deepEqual(result, { status: 'active' })
  assert.deepEqual(
    await staff.authorization.issueTeacherQuickCode(teacher, issue),
    result,
  )
  assert.equal(codes.length, 1)
  const replacement = {
    ...issue,
    requestId: crypto.randomUUID(),
    expiry: 'none' as const,
  }
  assert.deepEqual(
    await staff.authorization.issueTeacherQuickCode(teacher, replacement),
    result,
  )
  assert.equal(codes.length, 2)
  const next = await staff.authorization.teacherQuickCodeOptions(teacher)
  assert.deepEqual(next.active, {
    channel: 'email',
    hint: contacts[0].hint,
    expiry: null,
  })
  assert.ok(!JSON.stringify(next).includes(codes[1]))
  const denied = async (code: string) => {
    const response = await fetch(origin + '/auth/edaya/teacher-code', {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'X-Edaya-Client': 'native',
      },
      body: JSON.stringify({ code }),
    })
    assert.equal(response.status, 401)
    assert.equal((await response.json()).code, 'invalid_code')
  }
  await denied(codes[0])
  await staff.commands.updateTeacherStatus({ ...teacher, isActive: false })
  await denied(codes[1])
  await staff.commands.updateTeacherStatus({ ...teacher, isActive: true })
  console.log(
    'PASS Staff quick login code issuance, masked contact, school date expirations, repeat, replacement and inactive teacher denial',
  )
}
