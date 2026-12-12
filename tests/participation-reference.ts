import {
  AcademicPeriod,
  Guardian,
  withShortName,
} from '../../edaya_backend/package/domain-core/src/index'
import { createGuardianActorMetadata } from '../../edaya_backend/package/domain-authorization/src/index'
import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import data from './schools.json'

export async function participationReference(
  f: Awaited<ReturnType<typeof createCurriculumTestApp>>,
) {
  const r = f.schoolRepositories
  const app = f.app
  const { studentWorkflow: people } = app
  const period = data[0].periods![0]
  await r.academicPeriods.save(
    new AcademicPeriod(
      withShortName({
        ...period,
        startDate: new Date(period.startDate),
        endDate: new Date(period.endDate),
        createdAt: new Date(period.createdAt),
      } as any),
    ),
  )
  const studentId = 's1',
    academicYearId = 'y1',
    classSubjectId = 'literature-a',
    schoolId = 'eden',
    guardianId = 'guardian-id'
  const family = f.forActor(
    createGuardianActorMetadata({
      schoolId,
      academicYearId,
      guardianId,
      subjectId: 'family',
      requestId: 'curriculum',
      authenticatedAt: new Date(),
    }),
  )
  const g = data[0].guardians![0]
  await r.guardians.save(
    new Guardian({
      ...g,
      subjectId: 'family',
      createdAt: new Date(g.createdAt),
    }),
  )
  await people.registerStudent({
    schoolId,
    id: studentId,
    requestId: 'participation',
    firstName: 'Ben',
    lastName: 'Test',
  })
  const e = await people.enrollStudent({
    id: 'e-s1',
    studentId,
    classGroupId: 'a',
    enrolledAt: new Date('2026-09-01'),
  })
  await people.linkGuardianToStudent({
    id: 'family-link',
    guardianId,
    studentId,
  })
  const command = {
    requestId: 'annual',
    expectedRevisions: { [classSubjectId]: 0 },
    operations: [
      {
        studentClassEnrollmentId: e.id,
        classSubjectId,
        selection: { scope: 'annual' as const },
      },
    ],
  }
  const saved = await people.manageStudentSubjectEnrollments(command)
  const subjects = await app.getStudentSubjectEnrollments({
    studentId,
    academicYearId,
  })
  const roster = await app.getClassSubjectRoster({
    classSubjectId,
    at: new Date('2027-01-16'),
  })
  const curriculum = await family.getGuardianCurriculum({
    studentId,
    academicYearId,
    classSubjectId,
    view: 'logbook',
  })
  await people.manageStudentSubjectEnrollments({
    ...command,
    requestId: 'remove',
    expectedRevisions: { [classSubjectId]: 1 },
    operations: [
      { ...command.operations[0], selection: { scope: 'none' as const } },
    ],
  })
  await people.manageStudentSubjectEnrollments({
    ...command,
    requestId: 'return',
    expectedRevisions: { [classSubjectId]: 2 },
  })
  return { saved, subjects, roster, curriculum }
}
