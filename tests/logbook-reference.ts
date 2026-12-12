import { gradingReference } from './grading-reference'
import { assessmentsReference } from './assessments-reference'
import { incidentsReference } from './incidents-reference'
import { correctionsReference } from './corrections-reference'
import { participationReference } from './participation-reference'
import { LessonSession } from '../../edaya_backend/package/domain-core/src/index'
import { chapters, lessonDraft, entry, validation } from './logbook-data'
import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'

type Fixture = Awaited<ReturnType<typeof createCurriculumTestApp>>
export async function logbookReference(
  fixture: Fixture,
  teaching: Fixture['app'],
) {
  const { app, schoolRepositories: r } = fixture
  const row = lessonDraft()
  await r.lessonSessions.save(
    new LessonSession({
      ...row,
      startsAt: new Date(row.startsAt),
      endsAt: new Date(row.endsAt),
      createdAt: new Date(row.createdAt),
    }),
  )
  const chapterRows = []
  for (const chapter of chapters)
    chapterRows.push(
      (await app.academicsWorkflow.configureSubjectMatter(chapter)).data,
    )
  const saved = await teaching.teacherCorrectionsWorkflow.saveLogbook(
    structuredClone(entry),
  )
  const page = await teaching.getTeacherLogbook({
    classGroupId: 'a',
    classSubjectId: 'literature-a',
    view: 'recorded',
  })
  const validated =
    await app.teacherCorrectionsWorkflow.validateLogbook(validation)
  const eligibility = await teaching.getTeacherWorkflowState({
    proposal: entry.proposal,
  })
  const book = await app.getClassLogbook({
    classGroupId: 'a',
    classSubjectId: 'literature-a',
  })
  return {
    participation: await participationReference(fixture),
    assessments: await assessmentsReference(fixture, teaching),
    grading: await gradingReference(fixture),
    corrections: await correctionsReference(fixture, teaching),
    incidents: await incidentsReference(fixture, teaching),

    chapterRows,
    saved,
    page,
    validated,
    eligibility,
    book,
  }
}
