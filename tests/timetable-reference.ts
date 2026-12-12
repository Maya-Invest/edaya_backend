import { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import { createTestStaffActor } from '../../edaya_backend/package/domain-service/tests/support/test-actor'
import { createTeacherActorMetadata } from '../../edaya_backend/package/domain-authorization/src/index'
import {
  createInMemoryFileStorage,
  AcademicYear,
  ClassGroup,
  ClassSubject,
  GradeLevel,
  Subject,
  Teacher,
  TeacherAssignment,
  LessonSession,
  School,
  withShortName,
} from '../../edaya_backend/package/domain-core/src/index'
import { importsReference } from './imports-reference'
import { schedulingReference } from './scheduling-reference'
import { permissionReference } from './permission-reference'
import { communicationsReference } from './communications-reference'
import { curriculumReference } from './curriculum-reference'
import { intakeReference } from './intake-reference'
import { financeReference } from './finance-reference'
import { feedbackReference } from './feedback-reference'
import { schoolLifeReference } from './school-life-reference'
import { logbookReference } from './logbook-reference'
import { filesReference } from './files-reference'
import {
  documentsReference,
  schoolPapersReference,
  archiveReference,
} from './documents-reference'
import { renderProbe } from './reports-reference'
import fixtures from './schools.json'

export async function timetableReference() {
  const seed = fixtures[0]
  const actor = createTestStaffActor('eden', 'staff-id')
  const fileStorage = createInMemoryFileStorage()
  const renders: any[] = []
  const fixture = await createCurriculumTestApp(actor, {
    owner: true,
    fileStorage,
    documentRenderer: {
      async render(item) {
        renders.push(item)
        await renderProbe.capture?.()
        return {
          bytes: new TextEncoder().encode('%PDF-1.4 reference'),
          contentType: 'application/pdf',
          sha256: 'a'.repeat(64),
          renderId: crypto.randomUUID(),
        }
      },
    },
  })
  const r = fixture.schoolRepositories
  const app = fixture.app
  const fill = (doc: any) => ({
    ...doc,
    createdAt: new Date(doc.createdAt ?? '2025-01-01'),
  })
  await r.schools.save(
    new School(
      withShortName({
        ...fill(seed.school),
        financeCurrency: 'USD',
        ownerSubjectId: actor.subjectId,
      }),
    ),
  )
  const y = seed.years[0]
  await r.academicYears.save(
    new AcademicYear(
      withShortName({
        ...fill(y),
        startDate: new Date(y.startDate),
        endDate: new Date(y.endDate),
      }),
    ),
  )
  await r.gradeLevels.save(new GradeLevel(withShortName(fill(seed.grades[0]))))
  await r.classGroups.save(new ClassGroup(withShortName(fill(seed.classes[0]))))
  await r.subjects.save(new Subject(fill(seed.subjects[0])))
  await r.classSubjects.save(new ClassSubject(fill(seed.classSubjects[0])))
  await r.teachers.save(new Teacher(fill(seed.teachers[0])))
  for (const a of seed.assignments.slice(0, 2))
    await r.teacherAssignments.save(new TeacherAssignment(fill(a)))
  const row = seed.lessons[0]
  const id = { lessonSessionId: row.id }
  await r.lessonSessions.save(
    new LessonSession({
      ...fill(row),
      startsAt: new Date(row.startsAt),
      endsAt: new Date(row.endsAt),
    }),
  )
  const teacherId = 'teacher-id'
  const teaching = fixture.forActor(
    createTeacherActorMetadata({
      teacherId,
      schoolId: 'eden',
      subjectId: 't-account',
      academicYearId: 'y1',
      requestId: 'calendar',
      authenticatedAt: new Date(),
    }),
  )
  const range = {
    startDate: new Date('2026-11-10'),
    endDate: new Date('2026-11-11'),
  }
  const timetable = await teaching.getTeacherTimetable({ ...range, teacherId })
  const history = await teaching.getTeacherSessionHistory({
    ...range,
    teacherId,
    academicYearId: 'y1',
  })
  const group = await app.getClassGroupTimetable({
    ...range,
    classGroupId: 'a',
  })
  const logbook = await logbookReference(fixture, teaching)
  const edit = await app.schedulingWorkflow.updateLessonSession({
    ...id,
    displayLabel: 'Workshop 2',
  })
  const moved = await app.schedulingWorkflow.rescheduleOccurrence({
    ...id,
    startsAt: new Date('2026-11-11T09:00:00Z'),
    endsAt: new Date('2026-11-11T10:00:00Z'),
  })
  const cancelled = await app.schedulingWorkflow.cancelLessonSession(id)
  return {
    files: await filesReference(fixture, teaching, fileStorage),
    documents: await documentsReference(fixture, teaching, renders),
    life: await schoolLifeReference(fixture, teaching),
    feedback: await feedbackReference(fixture, teaching),
    finance: await financeReference(fixture),
    intake: await intakeReference(fixture),
    curriculum: await curriculumReference(fixture),
    communications: await communicationsReference(fixture),
    permissions: await permissionReference(fixture),
    scheduling: await schedulingReference(fixture),
    imports: await importsReference(fixture, renders),
    schoolPapers: await schoolPapersReference(fixture, renders),
    notices: (await r.messageDeliveries.list({})).map((d) => d.data),
    archive: await archiveReference(fixture, renders),
    logbook,
    timetable,
    history,
    group,
    edit: edit.data,
    moved: moved.data,
    cancelled: cancelled.data,
  }
}
