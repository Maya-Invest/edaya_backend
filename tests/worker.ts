import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { resolve } from 'node:path'
import { generateKeyPairSync, sign } from 'node:crypto'
import assert from 'node:assert/strict'
import { profileDelivery, verifyProfileInvites } from './profile-invitations'
import { importFormat } from '../bindings/imports'
import { teacherPolicy } from '../bindings/teacher-codes'
import { contractProxy } from './contract'
import { issuedCredentials } from './identity'
import { verifyStaffManagement } from './staff-management'
import { preferences } from './messaging'
import { conversations } from './conversations'
import { incidentData } from './incident-data'
import {
  verifyDocuments,
  documentBinding,
  closeRenderer,
  verifySchoolPapers,
  verifyArchives,
} from './documents'
import { verifyFiles } from './files'
import { verifyImports } from './imports'
import { verifyScheduling } from './scheduling'
import { verifyPermissions } from './permissions'
import { verifyCommunications } from './communications'
import { verifyCurriculum } from './curriculum'
import { verifyIntake } from './intake'
import { verifyFinance } from './finance'
import { verifyFeedback } from './feedback'
import { verifySchoolLife } from './school-life'
import { verifyReports } from './reports'
import { verifyGrading } from './grading'
import { verifyAssessments } from './assessments'
import { verifyIncidents } from './incidents'
import { verifyRegister } from './register'
import { verifyCorrections } from './corrections'
import { participationChecks } from './participation'
import { lessonDraft, entry } from './logbook-data'
import { chaptersSetup, logbookChecks } from './logbook'
import { verifyCalendar, verifyChanges } from './timetable'
import { verifyStaffStartup } from './staff'
import { verifyRegistration } from './registration'
import { verifyQuickCode } from './quick-code'
import { verifyTeachers, verifyTeacherAccess } from './teachers'
import {
  notices,
  outside,
  schoolNotices,
  localDelivery,
  workflowNotices,
} from './notifications'
import { verifyClaims, verifyInvitations, mail } from './invitations'
import { verifyAdmin, verifyPolicy } from './admin'
import { convertV4MiniflareOptions, Miniflare } from 'miniflare'
import { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'

const { privateKey, publicKey } = generateKeyPairSync('ec', {
  namedCurve: 'P-256',
})
const staffBrowser = process.argv.includes('--staff')
const proxy = contractProxy(staffBrowser ? 14986 : 0)
const audience = proxy.origin
const encoded = (v: unknown) =>
  Buffer.from(JSON.stringify(v)).toString('base64url')
const reference = Bun.spawnSync(['bun', 'tests/reference.ts'], {
  env: {
    ...process.env,
    NODE_ENV: 'test',
    EDAYA_SECOND_ATTENDANCE: process.argv.includes('--flutter') ? '1' : '0',
  },
})
assert.equal(reference.exitCode, 0, reference.stderr.toString())
const comparison = JSON.parse(reference.stdout.toString())
const now = Math.floor(Date.now() / 1000)
function token(sub: string, more: Record<string, unknown> = {}) {
  const now = Math.floor(Date.now() / 1000)
  const message =
    encoded({ alg: 'ES256', kid: 'test' }) +
    '.' +
    encoded({
      sub,
      iss: audience,
      aud: audience,
      iat: now,
      exp: now + 300,
      amr: ['otp'],
      email_verified: true,
      auth_time: now,
      ...more,
    })
  return (
    message +
    '.' +
    sign('sha256', Buffer.from(message), {
      key: privateKey,
      dsaEncoding: 'ieee-p1363',
    }).toString('base64url')
  )
}
const identity = await issuedCredentials(audience)
const fixtureSource = JSON.parse(readFileSync('tests/schools.json', 'utf8'))
fixtureSource[0].periods[0].shortName = 'Term 1'
fixtureSource[0].lessons.push(lessonDraft())
for (const permission of [
  'ACADEMIC_PROGRAM_MANAGE',
  'CLASS_LOGBOOK_READ',
  'CLASS_LOGBOOK_MANAGE',
  'CLASS_LOGBOOK_VALIDATE',
  'ATTENDANCE_VALIDATE',
  'ATTENDANCE_MANAGE',
  'DISCIPLINE_CREATE',
  'DISCIPLINE_MANAGE',
  'DISCIPLINE_READ',
  'DISCIPLINE_VALIDATE',
]) {
  fixtureSource[0].profiles[0].grants.push({
    permission,
    source: 'manual',
    scopes: [{ kind: 'school' }],
  })
}
fixtureSource[0].deliveries = notices
fixtureSource[0].school.financeCurrency = 'USD'
fixtureSource[0].school.ownerSubjectId = identity.subject
// Exercise the delegation permissions on an employee who is not an owner.
for (const key of [
  'years',
  'classes',
  'grades',
  'subjects',
  'classSubjects',
  'teachers',
  'assignments',
  'lessons',
  'periods',
  'definitions',
]) {
  fixtureSource[1][key] = JSON.parse(
    JSON.stringify(fixtureSource[0][key]).replaceAll('"eden"', '"other"'),
  )
}
fixtureSource[1].profiles[0].grants = fixtureSource[0].profiles[0].grants
fixtureSource[0].profiles[0].grants = [
  ...fixtureSource[0].profiles[0].grants,
  ...[
    'GRADE_READ',
    'GRADE_MANAGE',
    'GRADE_VALIDATE',
    'GRADE_SCALE_CONFIGURE',
    'REPORT_CARD_CONFIGURE',
    'REPORT_CARD_REVIEW_COMMENTS',
    'REPORT_CARD_GENERATE',
    'SCHOOL_CONFIGURE',
    'SCHOOL_LIFECYCLE_MANAGE',
    'ACADEMIC_CATALOG_MANAGE',
    'ACADEMIC_CATALOG_READ',
    'REPORT_CARD_PUBLISH',
    'REPORT_CARD_READ',
    'REPORT_CARD_COMMENT',
    'ASSESSMENT_READ',
    'ASSESSMENT_MANAGE',
  ].map((permission) => ({
    permission,
    source: 'manual',
    scopes: [{ kind: 'school' }],
  })),
]
fixtureSource[1].students = [
  {
    ...fixtureSource[0].students[0],
    schoolId: 'other',
    id: 'other-only-student',
  },
]
const fixtures = JSON.stringify(fixtureSource)
  .replaceAll('"owner"', JSON.stringify(identity.subject))
  .replaceAll('"other-user"', JSON.stringify(identity.nativeSubject))
  .replaceAll('"t-account"', JSON.stringify(identity.nativeSubject))
const platformFixtures = JSON.parse(readFileSync('tests/platform.json', 'utf8'))
platformFixtures.schools[0].ownerSubjectId = identity.subject
platformFixtures.deliveries = [...JSON.parse(fixtures)[0].deliveries, outside]
const failedJob = {
  kind: 'document.render',
  version: 1,
  attempts: 3,
  status: 'dead',
  failureCode: 'RENDER_TIMEOUT',
  schoolId: 'eden',
  updatedAt: '2026-10-31T08:30:00.000Z',
  retryable: false,
}
platformFixtures.jobs = [
  { ...failedJob, id: 'render-1' },
  { ...failedJob, id: 'unknown-result', failureCode: 'DELIVERY_UNCERTAIN' },
  { ...failedJob, id: 'disabled-school', schoolId: 'paused' },
  { ...failedJob, id: 'non-retryable', kind: 'send' },
  {
    ...failedJob,
    id: 'platform',
    kind: 'invite',
    schoolId: null,
    status: 'pending',
    failureCode: null,
  },
]
platformFixtures.memberships = JSON.parse(fixtures).flatMap((s) =>
  s.profiles.map((p) => [p.subjectId, p.schoolId]),
)
// An outdated lookup must never grant a profile in another school.
platformFixtures.memberships.push([identity.subject, 'other'])
const browserTest = process.argv.includes('--browser')
if (browserTest)
  platformFixtures.operators.push({
    ...platformFixtures.operators[0],
    id: 'browser-admin',
    subjectId: identity.subject,
    email: 'test-user@example.com',
  })
const invitationSecret = crypto.randomUUID()
const claims = identity.claims(invitationSecret, () => claimStub())
let claimStub: () => {
  fetch: (url: string, init: RequestInit) => Promise<Response>
}
let projectRevocation: Parameters<typeof identity.accounts>[0]
function backend(
  fixtures: string,
  delivery?: ReturnType<typeof localDelivery>,
) {
  const platformData = structuredClone(platformFixtures)
  if (delivery)
    platformData.schools[0].policy.notifications.enabled.push('push')
  return new Miniflare(
    convertV4MiniflareOptions({
      cf: false,
      host: '127.0.0.1',
      workers: [
        {
          name: 'edaya-rust-test',
          compatibilityDate: '2026-10-23',
          modules: [
            { type: 'ESModule', path: resolve('.local/worker/index.js') },
            {
              type: 'CompiledWasm',
              path: resolve('.local/worker/index_bg.wasm'),
            },
          ],
          r2Buckets: ['FILES'],
          serviceBindings: {
            ...(delivery ? { NOTIFICATIONS: delivery.handle } : {}),
            IDENTITY: identity.handler,
            DOCUMENT_RENDERER: documentBinding,
            IMPORT_FORMAT: importFormat,
            ADMIN_MAIL: mail,
            PROFILE_MAIL: delivery?.invite ?? profileDelivery,
            CLAIM_IDENTITY: claims,
            ACCOUNTS: identity.accounts((event) => projectRevocation(event)),
          },
          durableObjects: {
            SCHOOLS: { className: 'School', useSQLite: true },
            PLATFORM: { className: 'Platform', useSQLite: true },
          },
          bindings: {
            ...(delivery
              ? {
                  EDAYA_PHONE_METHODS: JSON.stringify({
                    business: ['sms', 'whatsapp'],
                    invitation: ['sms', 'whatsapp'],
                  }),
                }
              : {}),
            EDAYA_PUBLIC_ORIGIN: audience,
            EDAYA_FILE_SECRET: crypto.randomUUID(),
            EDAYA_FIXTURES: fixtures,
            EDAYA_INVITATION_SECRET: invitationSecret,
            EDAYA_PLATFORM_FIXTURES: JSON.stringify(platformData),
            EDAYA_ISSUER: audience,
            EDAYA_AUDIENCE: audience,
            EDAYA_JWKS: JSON.stringify({
              keys: [
                ...identity.keys,
                {
                  ...publicKey.export({ format: 'jwk' }),
                  kid: 'test',
                  alg: 'ES256',
                },
              ],
            }),
            EDAYA_ORIGINS: 'https://staff.test',
          },
        },
      ],
    }),
  )
}
const mf = backend(fixtures)
try {
  proxy.bind(await mf.ready)
  const origin = proxy.origin
  assert.ok(
    ['localhost', '127.0.0.1', '[::1]'].includes(new URL(origin).hostname),
  )
  const platform = await mf.getDurableObjectNamespace('PLATFORM')
  claimStub = () => platform.get(platform.idFromName('platform'))
  const schoolsNamespace = await mf.getDurableObjectNamespace('SCHOOLS')
  identity.projectLanguageVia(claimStub)
  identity.configureTeacherPolicy(
    teacherPolicy(claimStub, (id) =>
      schoolsNamespace.get(schoolsNamespace.idFromName(id)),
    ),
  )
  let failFirstProjection = true
  projectRevocation = async (event) => {
    if (failFirstProjection) {
      failFirstProjection = false
      throw new Error('simulated unavailable audit store')
    }
    const response = await platform
      .get(platform.idFromName('platform'))
      .fetch('https://edaya.internal/dispatch', {
        method: 'POST',
        body: JSON.stringify({
          path: 'internal-project-revocation',
          method: 'POST',
          principal: { subject: event.actorId, assurance: 'verified' },
          body: event,
        }),
      })
    if (!response.ok) throw new Error('projection failed')
  }
  const verifyNativeSignOut = await identity.verifyBinding(origin)
  const administrator = await verifyAdmin(origin, token)
  await identity.verifyRevocation()
  const headers = {
    Authorization: 'Bearer ' + identity.renewed,
    'X-Actor-Kind': 'staff',
    'X-Actor-Id': 'staff-id',
    'X-School-Id': 'eden',
    'Content-Type': 'application/json',
  }
  const path = '/core/authorization/effective-grants'
  async function check(expected: number, changes: Record<string, string>) {
    const response = await fetch(origin + path, {
      headers: { ...headers, ...changes },
    })
    assert.equal(response.status, expected, await response.text())
  }
  await check(200, { Authorization: 'Bearer ' + identity.first })
  await check(200, {})
  await check(401, { Authorization: '' })
  await check(401, { Authorization: headers.Authorization + 'x' })
  await check(401, {
    Authorization: 'Bearer ' + token('owner', { aud: 'elsewhere' }),
  })
  await check(401, {
    Authorization:
      'Bearer ' +
      token('owner', { exp: now - 1, iat: now - 120, auth_time: now - 120 }),
  })
  await check(403, { 'X-School-Id': 'other' })
  await check(403, { 'X-Academic-Year-Id': 'unknown' })
  await check(403, { 'X-Actor-Id': 'guardian-id' })
  await check(200, {
    'X-School-Id': 'other',
    Authorization: 'Bearer ' + identity.native,
  })
  console.log(
    'PASS pinned issuer browser and native credentials, renewal, signature, audience, expiry, profile, school and year checks',
  )
  function client(changes: Record<string, string> = {}) {
    return createSchoolClient({
      async request(method, path, options) {
        const activeHeaders = { ...headers, ...changes }
        activeHeaders.Authorization = await identity.renew(
          activeHeaders.Authorization,
        )
        const response = await fetch(origin + path, {
          method,
          headers: activeHeaders,
          body: JSON.stringify(options?.body),
        })
        const result = await response.json()
        if (!response.ok)
          throw Object.assign(new Error(JSON.stringify(result)), result, {
            status: response.status,
          })
        return result
      },
    })
  }
  async function exerciseArchive(archive: any) {
    const saved = JSON.parse(fixtures)
    Object.assign(saved[0], {
      school: { ...saved[0].school, city: 'Abidjan' },
      lessons: archive.lessons,
      periods: [...saved[0].periods, archive.annual],
      students: [
        archive.student,
        ...saved[0].students.filter((s: any) => s.id !== archive.student.id),
      ],
      enrollments: [archive.closed.data],
      // The PostgreSQL snapshot omits the two computed attendance getters.
      reports: JSON.parse(
        JSON.stringify(archive.reports, (k, v) => {
          if (k !== 'attendanceSummary') return v
          const total = v.presentCount + v.absenceCount + v.lateCount
          return {
            ...v,
            total,
            attendanceRate: total ? v.presentCount / total : 0,
          }
        }),
      ),
    })
    const archived = backend(JSON.stringify(saved))
    try {
      proxy.bind(await archived.ready)
      await verifyArchives(client(), archive)
    } finally {
      proxy.bind(await mf.ready)
      await archived.dispose()
    }
  }
  const provider = localDelivery()
  const deliveryBackend = backend(fixtures, provider)
  try {
    proxy.bind(await deliveryBackend.ready)
    const admin = await deliveryBackend.getDurableObjectNamespace('PLATFORM')
    identity.projectLanguageVia(() => admin.get(admin.idFromName('platform')))
    assert.equal((await identity.selectNotificationLanguage('fr')).locale, 'fr')
    const notice = await provider.verify(
      client(),
      client({ 'X-Actor-Kind': 'guardian', 'X-Actor-Id': 'guardian-id' }),
      async () =>
        (await deliveryBackend.getWorker()).scheduled({ cron: '* * * * *' }),
    )
    let log
    for (let i = 0; i < 60; i++) {
      const page = await administrator.op.listNotificationDeliveries({
        schoolId: 'eden',
        announcementId: 'delivery-trial',
      })
      if (page.items[0]?.status === 'sent') {
        log = await administrator.op.inspectNotificationDelivery({
          ...notice,
          schoolId: 'eden',
        })
        break
      }
      await Bun.sleep(100)
    }
    assert.ok(log)
    assert.equal(log.job?.status, 'sent')
    assert.equal(log.contactsMasked, true)
    assert.doesNotMatch(
      JSON.stringify(log),
      /test-user@example|fresh-device|test-installation/,
    )
    assert.ok((await administrator.op.getMetrics({})).coverageStart)
    console.log(
      'PASS Admin reads projected activity, channels and masked receipts from the school',
    )
  } finally {
    proxy.bind(await mf.ready)
    identity.projectLanguageVia(claimStub)
    await deliveryBackend.dispose()
  }
  const expected = comparison.records
  const school = client({
    'X-School-Id': 'sch1',
    'X-Actor-Id': 'user1',
    Authorization: 'Bearer ' + token('subject-test'),
  })
  const baselineTime = '2026-01-10T00:00:00.000Z'
  const placed = await school.commands.enrollStudent({
    id: 'e1',
    studentId: 'stu1',
    classGroupId: 'cg1',
    enrolledAt: baselineTime,
    createdAt: baselineTime,
  })
  const schoolId = 'sch1'
  assert.deepEqual(
    await school.queries.getAppShellCounts({
      schoolId,
      classGroupIds: ['cg1', 'cg2'],
    }),
    comparison.counts,
  )
  const observed = await school.queries.getSchoolOverview({
    schoolId,
    academicYearId: 'ay1',
    referenceDate: '2026-01-12',
  })
  for (const snapshot of [observed, comparison.dashboard]) {
    assert.equal(
      new Date(snapshot.generatedAt).toISOString(),
      snapshot.generatedAt,
    )
    snapshot.generatedAt = '<generated>'
  }
  assert.deepEqual(observed, comparison.dashboard)
  assert.deepEqual(
    await school.queries.getStudentDirectory({
      q: 'love',
      sort: 'name',
      limit: 1,
    }),
    comparison.directory,
  )
  assert.deepEqual(
    await school.queries.getClassRosterMemberIds({ classGroupId: 'cg1' }),
    comparison.roster,
  )
  const actual = [
    placed,
    await school.commands.promoteStudent({
      enrollmentId: 'e1',
      nextEnrollmentId: 'e2',
      nextClassGroupId: 'cg2',
      effectiveAt: '2026-07-01T00:00:00.000Z',
    }),
    await school.entities.enrollments.get('e1'),
  ]
  for (const rows of [actual, expected]) {
    assert.equal(new Date(rows[1].createdAt).toISOString(), rows[1].createdAt)
    rows[1].createdAt = '<generated>'
  }
  assert.deepEqual(actual, expected)
  assert.deepEqual(
    await school.queries.getStudentDirectory({
      view: 'class-roster',
      classGroupId: 'cg2',
    }),
    comparison.promoted,
  )
  console.log(
    'PASS TypeScript and Rust match on placement, promotion, history, counts, dashboard, roster and directory',
  )
  await verifyRegistration(school, comparison.registration)
  const effectiveAt = '2026-07-01T00:00:00.000Z'
  const julyEnd = '2026-07-31T00:00:00.000Z'
  const graduated = await school.commands.graduateStudent({
    enrollmentId: 'e2',
    effectiveAt: julyEnd,
    notes: ' Completed ',
  })
  assert.equal((await school.entities.students.get('stu1')).status, 'graduated')
  const studentId = 'stu-transfer'
  await school.commands.registerStudent({
    id: studentId,
    schoolId,
    requestId: studentId,
    firstName: 'Mat',
    lastName: 'Example',
  })
  await school.commands.enrollStudent({
    studentId,
    id: 'first',
    classGroupId: 'cg1',
    enrolledAt: baselineTime,
    createdAt: baselineTime,
  })
  const transfer = {
    enrollmentId: 'first',
    nextEnrollmentId: 'second',
    nextClassGroupId: 'cg2',
    effectiveAt,
  }
  await assert.rejects(
    school.commands.transferStudent({
      ...transfer,
      effectiveAt: '2025-12-01T00:00:00.000Z',
    }),
    { code: 'TRANSFER_EFFECTIVE_BEFORE_ENROLLMENT' },
  )
  const transferred = await school.commands.transferStudent(transfer)
  const completed = await school.commands.closeEnrollment({
    enrollmentId: 'second',
    endedAt: julyEnd,
    endReason: 'completed',
  })
  const decided = await school.commands.recordProgressionDecision({
    enrollmentId: 'second',
    decision: 'retained',
    decidedAt: julyEnd,
    notes: ' New term ',
  })
  const history = await school.queries.getStudentPlacementHistory({ studentId })
  const transitions = { graduated, transferred, completed, decided, history }
  for (const result of [transitions, comparison.transitions]) {
    for (const row of [
      result.graduated,
      result.transferred,
      result.completed,
      result.decided,
      ...result.history.enrollments,
    ]) {
      if (row.id === 'first') continue
      assert.equal(new Date(row.createdAt).toISOString(), row.createdAt)
      row.createdAt = '<generated>'
    }
  }
  assert.deepEqual(transitions, comparison.transitions)
  console.log(
    'PASS TypeScript and Rust match on transfers, closure, progression, placement history and graduation',
  )
  const staff = client()
  const employee = client({
    'X-School-Id': 'other',
    Authorization: 'Bearer ' + identity.native,
    'X-Academic-Year-Id': 'y1',
  })
  await verifyStaffManagement(school, employee, comparison.staff)
  await verifyTeachers(school, comparison.teachers)
  const teacherFor = (year: string) =>
    client({
      'X-Academic-Year-Id': year,
      Authorization: 'Bearer ' + identity.native,
      'X-Actor-Kind': 'teacher',
      'X-Actor-Id': 'teacher-id',
    })
  await verifyQuickCode(staff, fixtureSource[0], identity.teacherCodes, origin)
  await verifyTeacherAccess(
    client({ 'X-Academic-Year-Id': 'y1' }),
    teacherFor('y1'),
    client({ 'X-Academic-Year-Id': 'y2' }),
    teacherFor('y2'),
    comparison.teachers.grants,
  )
  await verifyCalendar(staff, teacherFor('y1'), comparison.calendar)
  const scheduled = await mf.getWorker('edaya-rust-test')
  await verifyInvitations(administrator, staff, teacherFor('y1'), () =>
    scheduled.scheduled({ cron: '* * * * *' }),
  )
  await verifyPolicy(administrator, staff, teacherFor('y1'))
  const unselected = client({
    'X-Actor-Id': '',
    'X-School-Id': '',
    'X-Actor-Kind': '',
  })
  const memberships = await unselected.authorization.profiles()
  assert.deepEqual(
    memberships.profiles.map((p) => [p.kind, p.schoolId]),
    [
      ['staff', 'eden'],
      ['guardian', 'eden'],
    ],
  )
  assert.deepEqual(
    await client({
      Authorization: 'Bearer ' + token('new-account'),
    }).authorization.profiles(),
    { profiles: [] },
  )
  assert.equal(
    (
      await client({
        'X-Actor-Id': '',
        'X-Actor-Kind': '',
      }).authorization.effectiveGrants()
    ).kind,
    'staff',
  )
  console.log(
    'PASS profile discovery before school selection and stale directory entries',
  )
  const { schools, academicYears } = staff.entities
  const schoolRows = await schools.list({ $limit: 1, $offset: 0 })
  assert.equal(schoolRows.length, 1)
  assert.equal(schoolRows[0].name, 'School eden')
  assert.deepEqual(await schools.count({}), { count: 1 })
  assert.deepEqual(await schools.one({ id: 'eden' }), schoolRows[0])
  assert.deepEqual(await schools.get('eden'), schoolRows[0])
  await assert.rejects(schools.get('nonexistent-compatibility-school'), {
    status: 404,
  })
  await assert.rejects(schools.get('other'), { status: 404 })
  assert.equal((await academicYears.get('y1')).status, 'published')
  assert.deepEqual(await academicYears.count({ schoolId: 'eden' }), {
    count: 2,
  })
  assert.equal((await academicYears.one({ status: 'published' })).id, 'y1')
  assert.deepEqual(await academicYears.list({ schoolId: 'other' }), [])
  const years = await academicYears.list({
    $and: [{ schoolId: 'eden' }, { id: { $in: ['y1', 'y2'] } }],
    $orderBy: [{ field: 'name', direction: 'desc' }],
    $offset: 1,
    $limit: 1,
  })
  assert.equal(years[0].id, 'y1')
  console.log(
    'PASS school and academic-year list, count, one, get, ordering, paging and missing entities',
  )
  assert.equal(
    (await staff.authorization.effectiveGrants()).assuranceLevel,
    'verified',
  )
  const body = (id: string) => ({
    id: 'e-' + id,
    studentId: id,
    classGroupId: 'a',
    enrolledAt: '2026-09-01T00:00:00.000Z',
  })
  const guardian = client({
    'X-Actor-Kind': 'guardian',
    'X-Actor-Id': 'guardian-id',
  })
  await preferences(staff, teacherFor('y1'), guardian, identity.deliveryCode)
  await schoolNotices(staff, teacherFor('y1'), guardian)
  const parents = staff.entities.guardians
  await assert.rejects(guardian.queries.getGuardianDirectory({}), {
    status: 403,
  })
  const links = staff.entities.guardianLinks
  const guardianId = 'guardian-id'
  const familyProfile = await parents.get(guardianId)
  assert.deepEqual(await parents.one({ id: guardianId }), familyProfile)
  assert.deepEqual(await parents.list({ hasAccess: true }), [familyProfile])
  assert.deepEqual(await parents.count({ schoolId: 'eden' }), { count: 1 })
  assert.deepEqual(
    await guardian.entities.guardians.get(guardianId),
    familyProfile,
  )
  assert.deepEqual(
    await guardian.entities.guardianLinks.count({ guardianId }),
    { count: 2 },
  )
  await assert.rejects(guardian.commands.enrollStudent(body('s1')), {
    status: 403,
  })
  const race = await Promise.allSettled(
    ['s1', 's2'].map((s) => staff.commands.enrollStudent(body(s))),
  )
  const success = race.filter((r) => r.status === 'fulfilled')
  const failed = race.filter((r) => r.status === 'rejected')
  assert.equal(success.length, 1, JSON.stringify(race))
  assert.equal(failed.length, 1)
  assert.equal(failed[0].reason.status, 409)
  assert.equal(failed[0].reason.code, 'CLASS_GROUP_CAPACITY_EXCEEDED')
  const original = success[0].value
  const relation = { guardianId, studentId: original.studentId }
  const initialLink = await links.one(relation)
  assert.deepEqual(await links.get(initialLink.id), initialLink)
  assert.deepEqual(await links.list(relation), [initialLink])
  const contact = { ...relation, canPickup: true, emergencyContactPriority: 1 }
  await assert.rejects(guardian.commands.updateGuardianStudentLink(contact), {
    status: 403,
  })
  const approvedContact =
    await staff.commands.updateGuardianStudentLink(contact)
  assert.equal(approvedContact.canPickup, true)
  assert.equal(approvedContact.emergencyContactPriority, 1)
  assert.equal(approvedContact.createdAt, initialLink.createdAt)
  const preference = {
    studentId: original.studentId,
    receivesAttendanceAlerts: false,
  }
  await assert.rejects(
    staff.commands.updateGuardianProfile({
      guardianId,
      studentNotificationPreferences: [preference, preference],
    }),
    { code: 'DUPLICATE_GUARDIAN_STUDENT_PREFERENCE' },
  )
  assert.deepEqual(await links.get(initialLink.id), approvedContact)
  await staff.commands.updateGuardianProfile({
    guardianId,
    studentNotificationPreferences: [preference],
  })
  assert.equal(
    (await links.get(initialLink.id)).receivesAttendanceAlerts,
    false,
  )
  assert.equal(
    (
      await links.one({
        guardianId,
        studentId: original.studentId === 's1' ? 's2' : 's1',
      })
    ).receivesAttendanceAlerts,
    true,
  )
  const cleared = await staff.commands.updateGuardianStudentLink({
    ...relation,
    emergencyContactPriority: null,
  })
  assert.equal(cleared.canPickup, true)
  assert.ok(!('emergencyContactPriority' in cleared))
  assert.deepEqual(
    await guardian.queries.getGuardianHome({
      studentId: original.studentId,
      academicYearId: 'y1',
      classGroupId: 'a',
      day: '2026-09-07',
    }),
    comparison.familyHome,
  )
  const students = staff.entities.students
  const enrollments = staff.entities.enrollments
  const winner = await students.get(original.studentId)
  const studentProfile = await staff.queries.getStudentProfile({
    studentId: original.studentId,
  })
  assert.deepEqual(studentProfile.profile, {
    student: winner,
    enrollmentId: original.id,
    classId: 'a',
    guardian: { firstName: 'Alex', lastName: 'Test' },
    average: 0,
    attendance: null,
  })
  assert.deepEqual(await students.one({ id: original.studentId }), winner)
  assert.deepEqual(await students.count({ status: 'active' }), { count: 3 })
  assert.deepEqual(await students.list({ id: { $in: [original.studentId] } }), [
    winner,
  ])
  assert.deepEqual(
    await enrollments.count({ classGroupId: 'a', status: 'active' }),
    { count: 1 },
  )
  assert.deepEqual(
    await enrollments.one({ studentId: original.studentId }),
    original,
  )
  assert.deepEqual(
    await enrollments.list({ academicYearId: 'y1', status: 'active' }),
    [original],
  )
  assert.deepEqual(
    (
      await guardian.entities.students.list({ id: { $in: ['s1', 's2', 's3'] } })
    ).map((s) => s.id),
    ['s1', 's2'],
  )
  await verifyStaffStartup(staff)
  const rosterQuery = { classGroupId: 'a' }
  assert.deepEqual(await staff.queries.getClassRosterMemberIds(rosterQuery), {
    studentIds: [original.studentId],
  })
  const directory = await staff.queries.getStudentDirectory({
    ...rosterQuery,
    view: 'class-roster',
  })
  assert.equal(directory.rows[0].guardianName, 'Alex Test')
  assert.equal(directory.rows[0].id, original.studentId)
  assert.equal(directory.rows[0].enrollmentId, original.id)
  assert.equal(directory.rows[0].average, 0)
  const restricted = await employee.queries.getStudentDirectory({})
  assert.deepEqual(
    restricted.rows.map((r) => r.id),
    ['other-only-student'],
  )
  assert.equal(restricted.rows[0].average, null)
  assert.equal(directory.rows[0].attendance, null)
  assert.equal(directory.total, 1)
  assert.equal(directory.limit, 25)
  const page = await staff.queries.getStudentDirectory({
    q: 'Test',
    sort: 'name',
    sortDir: 'desc',
    offset: 1,
    limit: 1,
  })
  assert.equal(page.rows[0].id, 's1')
  assert.equal(page.total, 3)
  assert.equal(
    (await staff.queries.getStudentDirectory({ q: 'Test ANn' })).rows[0].id,
    's2',
  )
  await assert.rejects(
    employee.queries.getStudentDirectory({ sort: 'average' }),
    {
      status: 403,
    },
  )
  await assert.rejects(guardian.queries.getClassRosterMemberIds(rosterQuery), {
    status: 403,
  })
  await assert.rejects(guardian.queries.getStudentDirectory({}), {
    status: 403,
  })
  const directoryPath = origin + '/core/directory/students?classGroupId=a'
  const cached = await fetch(directoryPath, { headers })
  assert.equal(cached.status, 200)
  assert.equal(cached.headers.get('cache-control'), 'private, no-cache')
  const tag = cached.headers.get('etag')
  assert.ok(tag)
  assert.equal((await cached.json()).total, 1)
  const conditional = { ...headers, 'If-None-Match': 'W/' + tag }
  const validated = await fetch(directoryPath, { headers: conditional })
  assert.equal(validated.status, 304)
  assert.equal(await validated.text(), '')
  assert.equal(
    (
      await fetch(directoryPath, {
        headers: {
          ...conditional,
          'X-Actor-Id': 'guardian-id',
          'X-Actor-Kind': 'guardian',
        },
      })
    ).status,
    403,
  )
  assert.equal(original.enrollmentIndex, 1)
  assert.deepEqual(
    await staff.commands.enrollStudent(body(original.studentId)),
    original,
  )
  assert.equal(
    (await staff.queries.getAttendanceRoster({ classGroupId: 'a' })).students[0]
      .id,
    original.studentId,
  )
  console.log(
    'PASS generated TS client, one seat under contention, retry, roster and guardian denial',
  )
  const conversationsStarted = await conversations(
    staff,
    teacherFor('y1'),
    guardian,
    original.studentId,
    comparison.conversations,
  )
  await chaptersSetup(staff, teacherFor('y1'), comparison.calendar.logbook)
  const cfg = resolve('../edaya_mobile/.dart_tool/package_config.json')
  const flutter = fileURLToPath(
    JSON.parse(readFileSync(cfg, 'utf8')).flutterRoot,
  )
  const dart = Bun.spawn(
    [
      process.env.DART_BIN ?? resolve(flutter, 'bin/cache/dart-sdk/bin/dart'),
      '--packages=' + cfg,
      'tests/teacher.dart',
      origin,
      original.studentId,
    ],
    {
      env: {
        ...process.env,
        EDAYA_TEST_TEACHER_CODE: identity.teacherCode,
        EDAYA_INCIDENT: JSON.stringify(incidentData(original.studentId)),
        EDAYA_LOGBOOK: JSON.stringify({
          entry,
          page: comparison.calendar.logbook.page,
        }),
      },
      stdout: 'inherit',
      stderr: 'inherit',
    },
  )
  assert.equal(await dart.exited, 0)
  await logbookChecks(staff, teacherFor('y1'), comparison.calendar.logbook)
  const overview = await staff.queries.getClassAttendanceOverview({
    classGroupId: 'a',
  })
  assert.equal(overview.days.length, 1)
  assert.equal(overview.days[0].recordedCount, 1)
  const detail = await staff.queries.getAttendanceSheetDetail({
    sheetId: overview.days[0].id,
  })
  assert.equal(detail.marks[0].studentId, original.studentId)
  assert.equal(detail.marks[0].status, 'absent')
  const updatedPage = await fetch(directoryPath, { headers: conditional })
  assert.equal(updatedPage.status, 200)
  assert.notEqual(updatedPage.headers.get('etag'), tag)
  assert.equal((await updatedPage.json()).rows[0].attendance, 0)
  const query = {
    schoolId: 'eden',
    academicYearId: 'y1',
    referenceDate: '2026-09-07',
  }
  const yearDashboard = await staff.queries.getSchoolOverview(query)
  assert.equal(yearDashboard.kpis.studentCount, 1)
  assert.equal(yearDashboard.kpis.absencesToday, 1)
  assert.equal(yearDashboard.kpis.attendanceRateToday, 0)
  assert.equal(yearDashboard.kpis.publishedReportCardCount, null)
  assert.equal(yearDashboard.areaHealth.academics.totalReportCards, null)
  assert.equal(yearDashboard.classRiskRows[0].riskLevel, 'needs_action')
  assert.equal(yearDashboard.classRiskRows.length, 1)
  const term = await staff.queries.getSchoolOverview({
    ...query,
    referenceDate: '2026-12-25',
    academicPeriodId: 'p1',
  })
  assert.equal(term.kpis.attendanceRateToday, null)
  assert.equal(term.kpis.unpublishedReportCardCount, 1)
  assert.equal(term.kpis.openIncidentCount, 1)
  assert.equal(term.classRiskRows[0].riskLevel, 'watch')
  assert.deepEqual(term.upcoming, [
    {
      id: 'period-end-p1',
      date: '2026-12-31',
      title: 'Term 1',
      kind: 'report_card_deadline',
      highlight: true,
    },
  ])
  await assert.rejects(
    staff.queries.getSchoolOverview({ ...query, schoolId: 'other' }),
    { status: 403 },
  )
  await assert.rejects(
    staff.queries.getSchoolOverview({
      ...query,
      academicPeriodId: 'p1',
      academicYearId: 'y2',
    }),
    { code: 'OVERVIEW_PERIOD_YEAR_MISMATCH' },
  )
  console.log(
    'PASS Staff overview, active students, absence risk, period deadline and scoped denials',
  )
  console.log('PASS staff reads teacher submission via generated web queries')
  const withdrawSelection = await participationChecks(
    staff,
    teacherFor('y1'),
    client({
      'X-Actor-Kind': 'guardian',
      'X-Actor-Id': 'guardian-id',
      'X-Academic-Year-Id': 'y1',
    }),
    original,
    comparison.calendar.logbook.participation,
  )
  await withdrawSelection()
  await verifyAssessments(
    staff,
    teacherFor('y1'),
    client({
      'X-Actor-Kind': 'guardian',
      'X-Actor-Id': 'guardian-id',
      'X-Academic-Year-Id': 'y1',
    }),
    original.studentId,
    comparison.calendar.logbook.assessments,
    {
      cfg,
      dart:
        process.env.DART_BIN ?? resolve(flutter, 'bin/cache/dart-sdk/bin/dart'),
      origin,
      token: await identity.teacherToken(),
    },
  )
  const family = Bun.spawn(
    [
      process.env.DART_BIN ?? resolve(flutter, 'bin/cache/dart-sdk/bin/dart'),
      '--packages=' + cfg,
      'tests/guardian.dart',
      origin,
      original.studentId,
    ],
    {
      stdin: 'pipe',
      stdout: 'pipe',
      stderr: 'inherit',
    },
  )
  try {
    const signals = family.stdout.getReader()
    const phase = await signals.read()
    assert.equal(new TextDecoder().decode(phase.value).trim(), 'otp')
    const code = identity.guardianCode()
    assert.ok(code)
    family.stdin.write(code + '\n')
    await family.stdin.flush()
    const first = await signals.read()
    assert.equal(new TextDecoder().decode(first.value).trim(), 'ready')
    if (process.argv.includes('--flutter')) {
      const mobile = Bun.spawn(['python3', 'scripts/flutter_tests.py'], {
        env: {
          ...process.env,
          EDAYA_TEST_IMAGES: resolve(
            '../edaya_backend/package/domain-service/tests/fixtures/upload-formats/synthetic',
          ),
          EDAYA_TEST_ORIGIN: origin,
          EDAYA_GUARDIAN_TOKEN: await identity.ownerToken(),
          EDAYA_GUARDIAN_SUBJECT: identity.subject,
          EDAYA_TEST_SUBJECT: identity.nativeSubject,
          EDAYA_TEST_STUDENT: original.studentId,
          EDAYA_TEST_TOKEN: await identity.teacherToken(),
        },
        stdout: 'inherit',
        stderr: 'inherit',
      })
      assert.equal(await mobile.exited, 0)
      const register = await staff.queries.getClassAttendanceOverview({
        classGroupId: 'a',
      })
      assert.equal(register.days.length, 2)
      assert.equal(
        register.days.reduce((total, day) => total + day.recordedCount, 0),
        2,
      )
      console.log(
        'PASS Flutter teacher controllers, SQLite outbox across restart and lost replies',
      )
    }
    await verifySchoolLife(
      staff,
      teacherFor('y1'),
      guardian,
      original.studentId,
      comparison.calendar.life,
    )
    await verifyFeedback(
      staff,
      teacherFor('y1'),
      guardian,
      original.studentId,
      comparison.calendar.feedback,
      async () => {
        family.stdin.write('survey\n')
        assert.equal(
          new TextDecoder().decode((await signals.read()).value).trim(),
          'rated',
        )
      },
      async () => {
        const reading = Bun.spawn(
          [
            process.env.DART_BIN ??
              resolve(flutter, 'bin/cache/dart-sdk/bin/dart'),
            '--packages=' + cfg,
            'tests/feedback.dart',
            origin,
          ],
          {
            env: {
              ...process.env,
              EDAYA_TEST_TOKEN: await identity.teacherToken(),
            },
            stdout: 'inherit',
            stderr: 'inherit',
          },
        )
        assert.equal(await reading.exited, 0)
      },
    )
    await verifyFinance(
      staff,
      teacherFor('y1'),
      guardian,
      original.studentId,
      comparison.calendar.finance,
      async () => {
        family.stdin.write('fees\n')
        assert.equal(
          new TextDecoder().decode((await signals.read()).value).trim(),
          'balances',
        )
      },
    )
    await verifyGrading(
      staff,
      teacherFor('y1'),
      original.studentId,
      comparison.calendar.logbook.grading,
    )
    const revisedReport = await verifyReports(
      staff,
      teacherFor('y1'),
      client({
        'X-Actor-Kind': 'guardian',
        'X-Actor-Id': 'guardian-id',
        'X-Academic-Year-Id': 'y1',
      }),
      original.studentId,
      comparison.calendar.logbook.corrections.reports,
      comparison.calendar.documents,
      {
        cfg,
        dart:
          process.env.DART_BIN ??
          resolve(flutter, 'bin/cache/dart-sdk/bin/dart'),
        origin,
        token: await identity.teacherToken(),
      },
    )
    family.stdin.write('published\n')
    await family.stdin.flush()
    assert.equal(
      new TextDecoder().decode((await signals.read()).value).trim(),
      'checked',
    )
    const bulletinUrl = await revisedReport()
    family.stdin.write('revised\n')
    await family.stdin.flush()
    assert.equal(
      new TextDecoder().decode((await signals.read()).value).trim(),
      'updated',
    )
    const portraitUrl = await verifyFiles(
      staff,
      teacherFor('y1'),
      guardian,
      comparison.calendar.files,
      origin,
      headers,
      original.studentId,
    )
    await verifyDocuments(
      staff,
      teacherFor('y1'),
      guardian,
      comparison.calendar.documents,
      original.studentId,
      original.studentId === 's1' ? 'staff-portrait' : 'sibling-portrait',
      origin,
      administrator.auditor,
    )
    await verifyIntake(
      staff,
      teacherFor('y1'),
      guardian,
      original.studentId,
      comparison.calendar.intake,
    )
    await verifyCurriculum(
      staff,
      teacherFor('y1'),
      guardian,
      comparison.calendar.curriculum,
    )
    await verifyCommunications(
      staff,
      teacherFor('y1'),
      guardian,
      comparison.calendar.communications,
      identity.subject,
    )
    await verifyPermissions(
      staff,
      teacherFor('y1'),
      guardian,
      comparison.calendar.permissions,
    )
    await verifyScheduling(
      client({ 'X-Academic-Year-Id': 'y1' }),
      teacherFor('y1'),
      guardian,
      comparison.calendar.scheduling,
    )
    await workflowNotices(
      staff,
      teacherFor('y1'),
      guardian,
      comparison.calendar.notices,
      original.studentId,
    )
    const revoke = { guardianId: 'guardian-id', hasAccess: false }
    await assert.rejects(guardian.commands.updateGuardianProfile(revoke), {
      status: 403,
    })
    const updated = await staff.commands.updateGuardianProfile(revoke)
    assert.equal(updated.hasAccess, false)
    assert.equal((await fetch(portraitUrl)).status, 403)
    assert.equal((await fetch(bulletinUrl)).status, 403)
    const deniedReply = await teacherFor('y1').queries.getConversation(
      conversationsStarted.thread,
    )
    assert.deepEqual(deniedReply.conversation.allowedActions, {
      reply: false,
      resolve: false,
      reason: 'The guardian no longer has family access',
    })
    await assert.rejects(
      teacherFor('y1').commands.replyConversation({
        ...conversationsStarted.thread,
        requestId: 'revoked',
        body: 'test',
        expectedVersion: 2,
      }),
      { status: 403 },
    )
    family.stdin.write('revoked\n')
  } finally {
    family.stdin.end()
  }
  assert.equal(await family.exited, 0)
  console.log(
    'PASS Dart guardian email OTP, session restoration, choices, paged attendance, school year, unrelated child and live staff revocation',
  )
  assert.deepEqual(
    (await unselected.authorization.profiles()).profiles.map((p) => p.kind),
    ['staff'],
  )
  await verifyCorrections(
    staff,
    teacherFor('y1'),
    comparison.calendar.logbook.corrections,
    original.studentId,
  )
  await verifyRegister(staff, teacherFor('y1'), original.studentId)
  await verifyIncidents(
    staff,
    teacherFor('y1'),
    original.studentId,
    comparison.calendar.logbook.incidents,
  )
  await verifyChanges(staff, teacherFor('y1'), comparison.calendar)
  await verifySchoolPapers(
    staff,
    teacherFor('y1'),
    comparison.calendar.schoolPapers,
    original.studentId,
  )
  const promotion = {
    enrollmentId: original.id,
    nextEnrollmentId: 'next',
    nextClassGroupId: 'b',
    effectiveAt: '2027-09-01T00:00:00.000Z',
  }
  const newLink = {
    id: 'link-third',
    guardianId,
    studentId: 's3',
    relationship: 'parent',
  }
  await assert.rejects(staff.commands.linkGuardianToStudent(newLink), {
    status: 403,
  })
  await assert.rejects(
    staff.commands.promoteStudent({
      ...promotion,
      nextEnrollmentId: original.id,
    }),
    { code: 'ENROLLMENT_ID_ALREADY_EXISTS' },
  )
  assert.deepEqual(await staff.entities.enrollments.get(original.id), original)
  const next = await staff.commands.promoteStudent(promotion)
  assert.equal(next.previousEnrollmentId, original.id)
  assert.equal(next.academicYearId, 'y2')
  assert.equal(next.enrollmentIndex, 2)
  assert.equal((await staff.queries.getStudentDirectory(rosterQuery)).total, 0)
  assert.deepEqual(
    await staff.queries.getClassRosterMemberIds({ classGroupId: 'b' }),
    { studentIds: [original.studentId] },
  )
  console.log(
    'PASS Staff student directory, scoped export, sorting, conditional reads and class reassignment',
  )
  const closed = await staff.entities.enrollments.get(original.id)
  assert.equal(closed.progressionDecision, 'promoted')
  assert.equal(closed.status, 'closed')
  assert.equal(closed.closedBy, 'staff-id')
  await assert.rejects(staff.commands.promoteStudent(promotion), {
    code: 'ENROLLMENT_NOT_ACTIVE',
  })
  assert.deepEqual(
    (await staff.queries.getAttendanceRoster({ classGroupId: 'a' })).students,
    [],
  )
  console.log(
    'PASS cross-year promotion, previous record, duplicate rejection and source roster',
  )
  const third = await staff.commands.enrollStudent(body('s3'))
  await staff.commands.closeEnrollment({
    enrollmentId: third.id,
    endedAt: '2027-06-30T00:00:00.000Z',
    endReason: 'completed',
  })
  assert.equal((await staff.queries.getStudentDirectory(rosterQuery)).total, 0)
  const linked = await staff.commands.linkGuardianToStudent(newLink)
  assert.deepEqual(
    await staff.commands.linkGuardianToStudent({
      ...newLink,
      id: 'second-attempt',
    }),
    linked,
  )
  assert.deepEqual(await links.count({ guardianId }), { count: 3 })
  await assert.rejects(guardian.entities.guardianLinks.list({ guardianId }), {
    status: 401,
  })
  console.log(
    'PASS guardian relationship reads, contact flags, per-child preferences, rollback and access removal',
  )
  if (browserTest || staffBrowser) {
    const baseline = JSON.parse(
      readFileSync('compatibility/baseline.json', 'utf8'),
    )
    for (const variant of [
      ...(browserTest ? ['off', 'on'] : []),
      ...(staffBrowser ? ['default', 'combined'] : []),
    ]) {
      const staffApp = variant === 'default' || variant === 'combined'
      proxy.serveApp(
        resolve(
          staffApp ? '.local/staff' : '.local/admin',
          baseline.commits.edaya_frontend,
          variant,
          staffApp ? 'apps/webapp/build' : 'apps/webadmin/build',
        ),
      )
      const browser = Bun.spawn(
        [
          'node',
          staffApp ? 'tests/staff-browser.mjs' : 'tests/admin-browser.mjs',
          origin,
          variant,
        ],
        { stdin: 'pipe', stdout: 'pipe', stderr: 'inherit' },
      )
      try {
        const signal = await browser.stdout.getReader().read()
        assert.equal(new TextDecoder().decode(signal.value).trim(), 'otp')
        const code = identity.guardianCode()
        assert.ok(code)
        browser.stdin.write(code + '\n')
      } finally {
        browser.stdin.end()
        assert.equal(await browser.exited, 0)
      }
      console.log(
        staffApp
          ? 'PASS Chromium Staff sign-in, dashboard, student, guardian, teacher and staff directories with ' +
              variant +
              ' shell'
          : 'PASS Chromium Admin sign-in, metrics, directory, reload with switches ' +
              variant,
      )
    }
  }
  async function acceptMobile(id: string) {
    const app = Bun.spawn(
      [
        process.env.DART_BIN ?? resolve(flutter, 'bin/cache/dart-sdk/bin/dart'),
        '--packages=' + cfg,
        'tests/guardian_invites.dart',
        origin,
        id,
      ],
      { stdin: 'pipe', stdout: 'pipe', stderr: 'inherit' },
    )
    try {
      const signal = await app.stdout.getReader().read()
      assert.equal(new TextDecoder().decode(signal.value).trim(), 'otp')
      const otp = identity.deliveryCode('native@example.com')
      assert.ok(otp)
      app.stdin.write(otp + '\n')
      await app.stdin.flush()
    } finally {
      app.stdin.end()
      assert.equal(await app.exited, 0)
    }
  }
  await verifyProfileInvites(
    staff,
    teacherFor('y1'),
    client,
    identity.native,
    acceptMobile,
    () => scheduled.scheduled({ cron: '* * * * *' }),
  )
  await verifyImports(
    client({ 'X-Academic-Year-Id': 'y1' }),
    teacherFor('y1'),
    comparison.calendar.imports,
  )
  await assert.rejects(
    staff.commands.requestDocumentIssuance(
      comparison.calendar.archive.commands[0],
    ),
    { code: comparison.calendar.archive.invalidCode },
  )
  await verifyClaims(
    origin,
    client,
    administrator.auditor,
    staff,
    identity.cookie(),
    () => scheduled.scheduled({ cron: '* * * * *' }),
    comparison.onboarding,
    comparison.academic,
  )
  await assert.rejects(staff.imports.history({}), { status: 403 })
  await exerciseArchive(comparison.calendar.archive)
  await verifyNativeSignOut()
  proxy.verify()
} finally {
  proxy.stop()
  await mf.dispose()
  await closeRenderer()
  await identity.close()
}
