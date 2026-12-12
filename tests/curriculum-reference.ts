import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
type Fixture = Awaited<ReturnType<typeof createCurriculumTestApp>>
export async function curriculumReference({
  app,
  schoolRepositories: db,
}: Fixture) {
  const api = app.academicsWorkflow,
    setup = app.setupWorkflow
  const schoolId = 'eden',
    academicYearId = 'y1'
  const grade = {
    id: 'college',
    schoolId,
    name: 'College',
    order: 10,
    cycle: 'Cycle 2',
  }
  const level = (await setup.configureGradeLevel(grade)).data
  const category = { id: 'exp', name: 'Experimental' }
  const family = (await api.configureSubjectCategory(category)).data
  const group = {
    id: 'new-a',
    schoolId,
    academicYearId,
    gradeLevelId: level.id,
    name: 'College A',
    capacity: 24,
    attendanceMode: 'daily' as const,
  }
  const room = (await setup.createClassGroup(group)).data
  const patch = {
    classGroupId: group.id,
    name: 'Class A',
    capacity: null,
    attendanceMode: 'session' as const,
  }
  const changed = (await setup.updateClassGroupConfiguration(patch)).data
  const subject = {
    id: 'biology',
    gradeLevelId: level.id,
    academicYearId,
    name: 'Biology',
    categoryId: family.id,
    coefficient: 1.5,
    isOptional: true,
    periodsPerWeek: 2,
    color: 'warm' as const,
    classSubjectIdsByClassGroupId: { [room.id]: 'new-bio' },
  }
  const course = (await api.configureSubject(subject)).data
  const workspace = await app.getClassTeachingWorkspace({
    classGroupId: group.id,
  })
  const offering = workspace.classSubjectsRaw[0]!
  const activate = {
    classSubjectId: offering.id,
    expectedParticipationRevision: offering.participationRevision,
    isOffered: true,
  }
  const activated = (await api.setClassSubjectOffered(activate)).data
  const workload = {
    classSubjectId: offering.id,
    periodsPerWeek: 4,
    minPeriodSpan: 1,
    maxPeriodSpan: 3,
  }
  const adjusted = (await api.configureClassSubjectTimetable(workload)).data
  const update = {
    subjectId: course.id,
    name: 'Life science',
    periodsPerWeek: 3,
    isOptional: false,
    expectedParticipationRevisions: {
      [offering.id]: activated.participationRevision,
    },
  }
  const amended = (await api.updateSubject(update)).data
  const other = (
    await setup.createClassGroup({ ...group, id: 'new-b', name: 'College B' })
  ).data
  const next = await app.getClassTeachingWorkspace({ classGroupId: group.id })
  const mirror = await app.getClassTeachingWorkspace({ classGroupId: other.id })
  const revision = (await db.gradeLevels.findById(level.id))!.data
  await api.removeSubject({ subjectId: course.id })
  await setup.removeClassGroup({ classGroupId: group.id })
  await setup.removeClassGroup({ classGroupId: other.id })
  const final = (await db.gradeLevels.findById(level.id))!.data
  return {
    grade,
    level,
    category,
    family,
    group,
    room,
    patch,
    changed,
    subject,
    course,
    workspace,
    activate,
    activated,
    workload,
    adjusted,
    update,
    amended,
    other,
    next,
    mirror,
    revision,
    final,
  }
}
