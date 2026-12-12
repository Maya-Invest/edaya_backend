import { school as schoolId, year as academicYearId } from './session.mjs'
const term = { academicYearId, academicPeriodId: 'ci-2025-t1' }
const group = { academicYearId, classGroupId: 'ci-6a' }
const schedule = { startDate: '2026-09-14', endDate: '2026-09-19' }
const child = { ...group, studentId: 'ci-s1', day: '2026-09-17' }
const query = (name) => '/core/queries/get-' + name
export const cases = [
  ['Session restore', 'staff', '/auth/edaya/session', {}],
  [
    'Access token',
    'staff',
    '/auth/edaya/access-token',
    (s) => ({ resource: s.base }),
  ],
  ['Profiles', 'staff', '/core/authorization/profiles'],
  ['Permissions', 'staff', '/core/authorization/effective-grants'],
  ['Shell counts', 'staff', query('app-shell-counts'), { schoolId }],
  ['Staff context', 'staff', query('staff-shell-supplement'), { schoolId }],
  ['Dashboard', 'staff', query('school-overview'), { schoolId, ...term }],
  ['Students', 'staff', '/core/directory/students?limit=30&offset=0'],
  [
    'Student search',
    'staff',
    '/core/directory/students?q=Kon%C3%A9&limit=30&offset=0',
  ],
  ['Teachers', 'staff', '/core/directory/teachers?limit=30&offset=0'],
  ['Guardians', 'staff', '/core/directory/guardians?limit=30&offset=0'],
  [
    'Assignments',
    'teacher',
    query('teacher-assignment-catalog'),
    { academicYearId },
  ],
  ['Roster', 'teacher', query('teacher-class-roster'), group],
  [
    'Timetable',
    'teacher',
    query('teacher-timetable'),
    { ...schedule, endDate: '2026-09-15', teacherId: 'ci-t1' },
  ],
  ['Children', 'guardian', '/core/guardian/child-choices'],
  ['Family home', 'guardian', query('guardian-home'), child],
  [
    'Child timetable',
    'guardian',
    query('student-timetable'),
    { ...schedule, studentId: 'ci-s1' },
  ],
  [
    'Teacher edit',
    'teacher',
    '/core/commands/update-teacher-self-profile',
    (_, i) => ({
      firstName: 'Mme',
      lastName: 'Touré',
      phone: i % 2 ? '0102030405' : '0102030406',
    }),
  ],
].map(([name, role, path, body]) => ({ name, role, path, body }))

export async function request(store, test, i = 0) {
  const { role, path, body } = test
  const s = store[role]
  const auth = path.startsWith('/auth/')
  const headers = {
    authorization: 'Bearer ' + (auth ? s.renewal : s.accessToken),
    'content-type': 'application/json',
    ...(auth
      ? { 'x-edaya-client': 'native' }
      : {
          'x-actor-kind': s.kind,
          'x-actor-id': s.actorId,
          'x-school-id': s.schoolId,
          'x-academic-year-id': s.year,
        }),
  }
  const payload = typeof body === 'function' ? body(s, i) : body
  const init = {
    method: payload ? 'POST' : 'GET',
    headers,
    redirect: 'error',
    body: JSON.stringify(payload),
    signal: AbortSignal.timeout(20000),
  }
  const start = performance.now()
  try {
    const res = await fetch(s.base + path, init)
    const bytes = await res.arrayBuffer()
    const ms = performance.now() - start
    let data
    try {
      data = JSON.parse(Buffer.from(bytes))
    } catch {}
    return { status: res.status, ms, bytes: bytes.byteLength, data }
  } catch (e) {
    return { status: e.name, ms: performance.now() - start, bytes: 0 }
  }
}

// Small semantic fingerprints catch successful but empty pages and scope mistakes.
// Only booleans and cardinalities are included in the published results.
export function check(name, d, i) {
  switch (name) {
    case 'Session restore':
      return d?.user?.id ? 1 : null
    case 'Access token':
      return d?.accessToken ? 1 : null
    case 'Profiles':
      return d?.profiles?.some(
        (p) => p.schoolId === schoolId && p.actorId === 'ci-st8',
      )
        ? d.profiles.length
        : null
    case 'Permissions':
      return d?.grants?.length || null
    case 'Shell counts':
      return d?.studentCount === 30 &&
        d.teacherCount === 5 &&
        d.guardianCount === 21
        ? d.staffCount
        : null
    case 'Staff context':
      return d?.classes?.length === 5 && d.counts?.studentCount === 30
        ? d.counts.staffCount
        : null
    case 'Dashboard':
      return d?.kpis?.studentCount === 30 && d?.classRiskRows?.length === 5
        ? (d.kpis.staffCount ?? d.actionItems.length)
        : null
    case 'Students':
      return d?.rows?.length === 30 && d.total >= 30 ? d.total : null
    case 'Student search':
      return d?.rows?.length === 1 && d.total === 1 ? 1 : null
    case 'Teachers':
      return d?.teachers?.length === 5 ? d.total : null
    case 'Guardians':
      return d?.guardiansRaw?.length === 21 && d.linksRaw?.length === 30
        ? d.total
        : null
    case 'Assignments':
      return d?.assignments?.length === 8 ? 8 : null
    case 'Roster':
      return d?.students?.length === 6 ? 6 : null
    case 'Timetable':
      return d?.teacherId === 'ci-t1' && d.events?.length === 2 ? 2 : null
    case 'Children':
      return d?.children?.length === 2 && d.enrollments?.length === 2 ? 2 : null
    case 'Family home':
      return d?.highlights && d.events?.length === 2 ? 2 : null
    case 'Child timetable':
      return d?.studentId === 'ci-s1' && d.events?.length === 5 ? 5 : null
    case 'Teacher edit':
      return d?.id === 'ci-t1' &&
        d.phone === (i % 2 ? '0102030405' : '0102030406')
        ? 1
        : null
    case 'Register student':
      return d?.id ? 1 : null
    default:
      throw Error('No validation for ' + name)
  }
}
