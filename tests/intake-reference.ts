import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
type Fixture = Awaited<ReturnType<typeof createCurriculumTestApp>>
export async function intakeReference(f: Fixture) {
  const api = f.app.academicsWorkflow,
    setup = f.app.setupWorkflow
  const discipline = { id: 'humanities', name: 'Humanities', shortName: 'HUM' }
  const status = { id: 'funded', name: 'Subsidized' }
  const role = { id: 'tutor', name: 'Tutor' }
  const created = [
    (await api.configureAcademicDiscipline(discipline)).data,
    (await api.configurePlacementStatus(status)).data,
    (await api.configureStaffRole(role)).data,
  ]
  const student = {
    studentId: 's1',
    academicYearId: 'y1',
    placementStatusId: status.id,
    isRepeating: true,
  }
  const teacher = {
    teacherId: 'teacher-id',
    academicYearId: 'y1',
    disciplineIds: [discipline.id],
    declaredHours: 12.5,
    hoursPeriod: 'other' as const,
    hoursPeriodLabel: 'Cycle',
  }
  const pupil = (await api.upsertStudentAcademicYearProfile(student)).data
  const member = (await api.upsertTeacherAcademicYearProfile(teacher)).data
  const disabled = (
    await api.configurePlacementStatus({
      ...status,
      name: 'Old grant',
      isActive: false,
    })
  ).data
  const updated = (
    await api.upsertStudentAcademicYearProfile({
      ...student,
      isRepeating: null,
    })
  ).data
  const changed = (
    await api.upsertTeacherAcademicYearProfile({
      teacherId: teacher.teacherId,
      academicYearId: 'y1',
      hoursPeriod: 'week',
      hoursPeriodLabel: null,
    })
  ).data
  await api.removeTeacherAcademicYearProfile({ id: member.id })
  await api.removeStudentAcademicYearProfile({ id: pupil.id })
  const fix = {
    group: 'students' as const,
    entityId: 's1',
    expectedIdentifier: null,
    identifier: 'cor-204',
    requestId: 'correct',
  }
  const corrected = await setup.correctHumanIdentifier(fix)
  await setup.correctHumanIdentifier({
    ...fix,
    expectedIdentifier: corrected.identifier,
    identifier: null,
    requestId: 'clear',
  })
  const update = {
    schoolId: 'eden',
    shortName: 'Eden',
    city: 'Abidjan',
    timetableMinPeriodSpan: 1,
    timetableMaxPeriodSpan: 3,
  }
  const school = (await setup.updateSchoolConfiguration(update)).data
  return {
    discipline,
    status,
    role,
    created,
    student,
    teacher,
    pupil,
    member,
    disabled,
    updated,
    changed,
    fix,
    corrected,
    update,
    school,
  }
}
