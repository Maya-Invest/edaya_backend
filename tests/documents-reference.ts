import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import { createGuardianActorMetadata } from '../../edaya_backend/package/domain-authorization/src/index'
import { dispatchDocumentRender } from '../../edaya_backend/package/domain-service/src/capabilities/documents/durable-document-render'
type Fixture = Awaited<ReturnType<typeof createCurriculumTestApp>>
export async function documentsReference(
  f: Fixture,
  teacher: Fixture['app'],
  renders: any[],
) {
  const family = f.forActor(
    createGuardianActorMetadata({
      schoolId: 'eden',
      academicYearId: 'y1',
      guardianId: 'guardian-id',
      subjectId: 'family',
      requestId: 'documents',
      authenticatedAt: new Date(),
    }),
  )
  const staff = f.app.documentsWorkflow,
    child = { studentId: 's1', academicYearId: 'y1' }
  const catalog = await staff.listDocumentTemplates()
  const operations = await teacher.documentsWorkflow.listDocumentTemplates()
  const visible = await family.documentsWorkflow.listDocumentTemplates()
  const commands = [
    {
      id: 'official',
      requestId: 'certificate',
      templateKey: 'schooling-certificate.v1',
      locale: 'en',
      sourceId: 'e-s1',
    },
    {
      id: 'student-card',
      requestId: 'card',
      templateKey: 'student-id-card.v1',
      locale: 'fr',
      sourceId: 's1',
    },
    {
      id: 'enrolment',
      requestId: 'proof',
      templateKey: 'enrollment-record.v1',
      sourceId: 'e-s1',
    },
    {
      id: 'meeting',
      requestId: 'meet',
      templateKey: 'convocation.v1',
      sourceId: 's1',
      staffFields: {
        date: '2027-02-02',
        reason: 'Academic planning',
        recipient: 'Family',
        location: 'Office',
      },
    },
    {
      id: 'roll',
      requestId: 'register',
      templateKey: 'attendance-sheet.v1',
      sourceId: 'a:2026-09-07',
    },
    {
      id: 'list',
      requestId: 'list',
      templateKey: 'class-roster.v1',
      sourceId: 'a',
    },
  ]
  const requested = []
  for (const c of commands)
    requested.push(
      await (
        c.id === 'list' ? teacher.documentsWorkflow : staff
      ).requestDocumentIssuance(c as any),
    )
  for (let i = 0; i < 3; i++) await dispatchDocumentRender(f.application)
  const ready = await Promise.all(
    commands.map(({ id }) => staff.getDocumentIssuance({ id })),
  )
  const papers = await family.getGuardianPapers(child)
  const data = Object.fromEntries(
    renders.map((v) => [v.templateKey, v.payload]),
  )
  return {
    catalog,
    operations,
    visible,
    commands,
    requested,
    ready,
    papers,
    reports: await staff.listDocumentIssuances({
      templateKey: 'report-card.v1',
    }),
    revised: await family.getGuardianPeriodResults({
      studentId: 's1',
      periodId: 'p1',
    }),
    data,
  }
}
export async function schoolPapersReference(f: Fixture, renders: any[]) {
  const docs = f.app.documentsWorkflow
  const commands = [
    {
      templateKey: 'incident-report.v1',
      sourceId: 'school-case',
      locale: 'en',
    },
    {
      templateKey: 'logbook.v1',
      sourceId: 'a',
      classSubjectId: 'literature-a',
      locale: 'fr',
    },
    { templateKey: 'annual-transcript.v1', sourceId: 'annual', locale: 'en' },
  ].map((v, i) => ({
    ...v,
    id: 'school-paper-' + i,
    requestId: 'publish-paper-' + i,
  }))
  const offset = renders.length
  for (const cmd of commands) await docs.requestDocumentIssuance(cmd as any)
  for (let i = 0; i < 3; i++) await dispatchDocumentRender(f.application)
  const ready = await Promise.all(
    commands.map((cmd) => docs.getDocumentIssuance({ id: cmd.id })),
  )
  return {
    commands,
    ready,
    data: commands.map(
      (c) =>
        renders.slice(offset).find((v) => v.templateKey === c.templateKey)
          ?.payload,
    ),
  }
}
import {
  AcademicPeriod,
  LessonSession,
  Student,
} from '../../edaya_backend/package/domain-core/src/index'
export async function archiveReference(f: Fixture, renders: any[]) {
  const r = f.schoolRepositories
  const docs = f.app.documentsWorkflow
  const report = {
    templateKey: 'annual-report-card.v1',
    sourceId: 'annual',
    locale: 'fr',
  }
  let invalidCode
  try {
    await docs.requestDocumentIssuance({
      ...report,
      requestId: 'invalid-range',
    } as any)
  } catch (e: any) {
    invalidCode = e.code
  }
  // Older calendars can have an enclosing annual period. Current period creation
  // rejects overlaps, so use the same stored dates in the two isolated fixtures.
  const current = (await r.academicPeriods.findById('aggregate'))!
  const annual = new AcademicPeriod({
    ...current.data,
    startDate: new Date('2026-09-01'),
  })
  await r.academicPeriods.save(annual)
  const person = (await r.students.findById('s1'))!
  await r.students.save(
    new Student({ ...person.data, photoAttachmentId: undefined }),
  )
  const lesson = (await r.lessonSessions.findById('workshop'))!
  const scheduled = new LessonSession({
    ...lesson.data,
    id: 'generated',
    timetableGenerated: true,
    scheduleId: 'generated-grid',
    sessionNote: undefined,
  })
  await r.lessonSessions.save(scheduled)
  const closed = await f.app.studentWorkflow.closeEnrollment({
    enrollmentId: 'e-s1',
    endedAt: new Date('2027-07-29'),
    endReason: 'withdrawn' as any,
  })
  const commands = [
    report,
    {
      templateKey: 'withdrawal-certificate.v1',
      sourceId: 'e-s1',
      locale: 'fr',
    },
    {
      templateKey: 'class-timetable.v1',
      sourceId: 'a',
      locale: 'en',
      academicYearId: 'y1',
    },
    {
      templateKey: 'teacher-timetable.v1',
      sourceId: 'teacher-id',
      teacherId: 'teacher-id',
      locale: 'fr',
      academicYearId: 'y1',
    },
  ].map((v, i) => ({ ...v, id: 'archive-' + i, requestId: 'archive-' + i }))
  const offset = renders.length
  for (const cmd of commands) await docs.requestDocumentIssuance(cmd as any)
  for (let i = 0; i < 4; i++) await dispatchDocumentRender(f.application)
  const ready = await Promise.all(
    commands.map((cmd) => docs.getDocumentIssuance({ id: cmd.id })),
  )
  return {
    invalidCode,
    commands,
    ready,
    closed,
    annual: annual.data,
    lessons: (
      await r.lessonSessions.list({
        schoolId: 'eden',
        timetableGenerated: true,
      })
    ).map((x) => x.data),
    student: (await r.students.findById('s1'))!.data,
    reports: await Promise.all(
      ['annual', 'bulletin'].map(
        async (id) => (await r.results.findById(id))!.data,
      ),
    ),
    data: commands.map(
      (c) =>
        renders.slice(offset).find((v) => v.templateKey === c.templateKey)
          ?.payload,
    ),
  }
}
