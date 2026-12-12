// Translate the shared demo-ci dataset to the existing InitialSchool port.
// Fixture accounts go through registration and their real subjects are used.
import { readFileSync } from 'node:fs'
import { createHash } from 'node:crypto'
// A one-pixel JPEG for exercising private student photo downloads.
const portrait = Buffer.from(
  '/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQH/wAALCAABAAEBAREA/8QAJgABAAAAAAAAAAAAAAAAAAAAABABAAAAAAAAAAAAAAAAAAAAAP/aAAgBAQAAPwA//9k=',
  'base64',
)
const read = (name) => JSON.parse(readFileSync(name, 'utf8'))
const createdAt = '2026-09-01T00:00:00.000Z'
const stamp = (row) => ({ ...row, createdAt })
const date = (day) => day + 'T00:00:00.000Z'
const span = (row) => ({
  ...stamp(row),
  startDate: date(row.startDate),
  endDate: date(row.endDate),
})
export async function seed(data, signup) {
  const e = data.entities
  const schoolId = data.schoolId
  const roles = {
    'ci-st5': 'role-director',
    'ci-st3': 'role-coordinator',
    'ci-st4': 'role-accountant',
    'ci-st7': 'role-educator',
  }
  const presets = read('compatibility/permission-presets.json')
  // School leadership can inspect report models. Editing the grading
  // policy belongs to the owner in this demo.
  const director = read('compatibility/permissions.json')
    .items.filter(
      (p) => p.staffAssignable && p.permission !== 'REPORT_CARD_CONFIGURE',
    )
    .map((p) => p.permission)
  const profiles = []
  for (const [kind, people] of [
    ['staff', e.staffMembers],
    ['teacher', e.teachers],
    ['guardian', e.guardians],
  ]) {
    for (const person of people) {
      if (!person.email) continue
      person.subjectId = await signup(person.email)
      const role = presets.find((r) => r.id === roles[person.id])
      const permissions =
        role?.id === 'role-director' ? director : (role?.permissions ?? [])
      const grants = permissions.map((permission) => ({
        permission,
        source: 'manual',
        scopes: [{ kind: 'school' }],
      }))
      profiles.push({
        schoolId,
        kind,
        actorId: person.id,
        subjectId: person.subjectId,
        grants,
      })
    }
  }
  const ownerSubjectId = e.staffMembers.find((m) => m.id === 'ci-st8').subjectId
  const school = {
    ...stamp(e.school),
    shortName: e.school.name,
    ownerSubjectId,
  }
  const year = e.academicYear.id
  const scales = e.gradeScales.map((s) => ({ ...stamp(s), revision: 1 }))
  const configs = data.extensions.reportConfigurationFixtures
  const modules = configs.flatMap((config) =>
    config.modules.map((m) => ({
      ...stamp(m),
      shortName: m.name,
      schoolId,
      academicYearId: year,
      gradeLevelId: config.gradeLevelId,
    })),
  )
  const grades = e.gradeLevels.map((g) => {
    const config = configs.find((c) => c.gradeLevelId === g.id)
    return {
      ...stamp(g),
      reportSettings: [
        {
          academicYearId: year,
          revision: 1,
          passThreshold: config.passThreshold,
        },
      ],
      gradingPolicies: [
        {
          academicYearId: year,
          revision: 1,
          scale: scales.find((s) => s.id === config.gradeScaleId),
          status: 'completed',
        },
      ],
    }
  })
  const marks = Object.entries(data.extensions.assessmentResultScores).flatMap(
    ([assessmentId, scores]) =>
      Object.entries(scores).map(([studentId, score]) => ({
        id: assessmentId + ':' + studentId,
        assessmentId,
        studentId,
        score,
        designation: 'scored',
        revision: 1,
        createdAt: e.inClassAssessments.find((a) => a.id === assessmentId)
          .endsAt,
      })),
  )
  const templateId = 'ff-template-' + schoolId
  const checksum = createHash('sha256').update(portrait).digest('hex')
  const studentPhotos = e.students.map((student) => {
    const id = 'portrait-' + student.id
    return {
      id,
      schoolId,
      ownerKind: 'student',
      ownerId: student.id,
      purpose: 'student.portrait',
      fileName: 'portrait.jpg',
      mimeType: 'image/jpeg',
      sizeBytes: portrait.length,
      createdAt,
      storageKey: [schoolId, 'accepted', id, checksum, 'portrait.jpg'].join(
        '/',
      ),
      status: 'ready',
      checksum,
      uploadedById: 'ci-st8',
    }
  })
  const history = {
    studentPhotos,
    cancellations: e.studentServiceEnrollments
      .filter((s) => s.cancelCharge)
      .map((s) => ({
        requestId: 'cancel:' + s.id,
        chargeId: s.id,
        ...s.cancelCharge,
      })),
    waivers: e.studentServiceEnrollments
      .filter((s) => s.waive)
      .map((s) => ({
        requestId: 'waive:' + s.id,
        chargeId: s.id,
        ...s.waive,
      })),
    forms: [
      {
        id: templateId,
        title: 'Évaluation des familles',
        allowComment: false,
        isDefault: true,
        questions: [
          'Clarté des explications',
          'Suivi des élèves',
          'Communication avec les familles',
        ].map((label, i) => ({
          id: 'question-' + (i + 1),
          order: i + 1,
          label,
        })),
        createdAt,
        updatedAt: createdAt,
      },
    ],
    campaigns: [
      {
        id: 'ff-campaign-' + schoolId,
        templateId,
        title: 'Évaluation des familles — ' + e.academicPeriods[0].name,
        status: 'draft',
        academicYearId: year,
        academicPeriodId: e.academicPeriods[0].id,
        classGroupIds: e.classGroups.map((c) => c.id),
        createdAt,
        updatedAt: createdAt,
      },
    ],
    chapters: e.subjectMatters.map((c) => ({
      ...stamp(c),
      progressWeight: 1,
      shortName: c.name,
    })),
    services: e.catalogServices,
    subscriptions: e.studentServiceEnrollments.map((s) => ({
      ...s,
      studentIds: [s.studentId],
    })),
    payments: e.payments,
    scales,
    modules,
    assessments: [...e.inClassAssessments, ...e.homeworkAssessments].map(stamp),
    marks: [
      ...marks,
      ...e.homeworkSubmissions.map((m) => ({ ...stamp(m), revision: 1 })),
    ],
    reports: data.extensions.reportCardResults.map((r) => ({
      ...r,
      generatedAt: date(r.generatedAt),
      publishedAt: r.publishedAt && date(r.publishedAt),
    })),
  }
  const lessons = data.extensions.schedulingSlots.flatMap(
    ({ slotId, teacherId, schedule: s }) => {
      const day = [
        'monday',
        'tuesday',
        'wednesday',
        'thursday',
        'friday',
        'saturday',
        'sunday',
      ].indexOf(s.dayOfWeek)
      if (day < 0) return []
      const when = '2026-09-' + (14 + day) + 'T'
      return [
        {
          id: slotId,
          scheduleId: s.id,
          schoolId,
          classGroupId: s.classGroupId,
          classSubjectId: s.classSubjectId,
          startsAt: when + s.startTime + ':00.000Z',
          endsAt: when + s.endTime + ':00.000Z',
          status: 'pending',
          timetableTeacherIds: [teacherId],
          displayLabel: s.title,
          createdAt,
        },
      ]
    },
  )
  const attendance = data.extensions.attendanceSessions
  history.progress = data.extensions.schedulingSessionProgressAnchors.map(
    (a) => {
      const lesson = lessons.find((l) => l.scheduleId === a.scheduleId)
      return {
        ...a.progress,
        lessonSessionId: lesson.id,
        recordedAt:
          lesson.startsAt.slice(0, 11) + a.recordedAtTime + ':00.000Z',
      }
    },
  )
  history.daily = data.extensions.dailyAttendanceDays.map(
    ({ classGroupId, date, attendanceByStudent }) => ({
      requestId: 'daily:' + classGroupId + ':' + date,
      expectedVersion: 0,
      occurrence: { kind: 'daily', classGroupId, date },
      entries: Object.entries(attendanceByStudent).map(
        ([studentId, status]) => ({ studentId, status }),
      ),
    }),
  )
  history.calls = []
  for (const { session: s, records } of [
    ...attendance.absenceSessions,
    attendance.todaySession,
  ]) {
    const group = e.classGroups.find((c) => c.id === s.classGroupId)
    if (group.attendanceMode !== 'session') continue
    const lessonSessionId = s.scheduleId + ':' + s.date
    lessons.push({
      id: lessonSessionId,
      scheduleId: s.scheduleId,
      schoolId,
      classGroupId: s.classGroupId,
      classSubjectId: s.classSubjectId,
      startsAt: s.date + 'T' + s.startTime + ':00.000Z',
      endsAt: s.date + 'T' + s.endTime + ':00.000Z',
      status: 'completed',
      displayLabel: s.title,
      createdAt,
      timetableTeacherIds: e.teacherAssignments
        .filter((t) => t.classSubjectId === s.classSubjectId)
        .map((t) => t.teacherId),
    })
    history.calls.push({
      requestId: lessonSessionId,
      expectedVersion: 0,
      occurrence: { kind: 'lesson', lessonSessionId },
      entries: e.enrollments
        .filter((p) => p.classGroupId === group.id)
        .map(({ studentId }) => {
          const mark = records.find((r) => r.studentId === studentId)
          return {
            studentId,
            status: mark?.status ?? 'present',
            notes: mark?.reason,
          }
        }),
    })
  }
  const schools = [
    {
      school,
      profiles,
      history,
      grades,
      lessons,
      classes: e.classGroups.map((r) => ({
        ...r,
        gradeOrder: grades.find((g) => g.id === r.gradeLevelId).order,
      })),
      years: [{ ...span(e.academicYear), status: 'published' }],
      periods: e.academicPeriods.map((p) => ({
        ...span(p),
        type: 'trimester',
        isPublished: true,
      })),
      definitions: e.periodDefinitions.map(stamp),
      staff: e.staffMembers.map((r) => ({
        ...stamp(r),
        accountKind: 'human',
        isActive: true,
        onboardingWizardCompletedAt: createdAt,
      })),
      assignments: e.teacherAssignments.map((r) => ({
        ...stamp(r),
        status: 'active',
      })),
      teachers: e.teachers.map(stamp),
      subjects: e.subjects.map((r) => ({
        ...stamp(r),
        shortName: r.code ?? r.name,
        reportModuleId: modules.find((m) => m.subjectIds.includes(r.id))?.id,
      })),
      classSubjects: e.classSubjects.map(stamp),
      guardians: e.guardians.map(stamp),
      links: e.guardianLinks.map(stamp),
      students: e.students.map((s) => ({
        ...stamp(s),
        birthDate: s.birthDate ? date(s.birthDate) : undefined,
        status: 'active',
      })),
      enrollments: e.enrollments.map((r) => ({
        ...stamp(r),
        status: 'active',
        enrolledAt: date(e.academicYear.startDate),
      })),
    },
  ]
  const {
    settings,
    schools: [example],
  } = read('tests/platform.json')
  const tenant = {
    ...example,
    id: schoolId,
    name: school.name,
    shortName: school.name,
    ownerSubjectId,
    policy: { ...example.policy, organizationId: null },
  }
  const platform = {
    settings,
    schools: [tenant],
    memberships: profiles.map((p) => [p.subjectId, schoolId]),
    operators: [],
    organizations: [],
  }
  // The owner also manages a smaller campus. Use distinct IDs in its own
  // school database and publish the same subject's second membership.
  const id = 'sch-edaya-central'
  const name = 'École EDaya — Central'
  const central = { ...school, id, name, shortName: 'Central' }
  const staff = {
    ...schools[0].staff.find((r) => r.subjectId === ownerSubjectId),
    id: id + '-owner',
    schoolId: id,
  }
  schools.push({
    school: central,
    staff: [staff],
    profiles: [
      {
        schoolId: id,
        kind: 'staff',
        actorId: staff.id,
        subjectId: ownerSubjectId,
        grants: [],
      },
    ],
    years: [{ ...schools[0].years[0], schoolId: id, id: id + '-2025-ci' }],
    grades: [{ ...stamp(e.gradeLevels[0]), schoolId: id, id: id + '-6e' }],
    classes: [],
    students: [],
  })
  platform.schools.push({ ...tenant, id, name, shortName: central.shortName })
  platform.memberships.push([ownerSubjectId, id])
  const objects = studentPhotos.map((photo) => ({
    key: 'rust/schools/' + photo.storageKey,
    bytes: portrait,
    contentType: photo.mimeType,
  }))
  return { platform, schools, objects }
}
