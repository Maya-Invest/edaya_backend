import { AssessmentKind, DisciplinaryAction, Incident, IncidentKind, withShortName } from '@edaya/core'
import { describe, expect, test } from 'bun:test'
import { dispatchSchoolCommand } from '../../../src/services/commands/school-command-handlers'
import { createReportCardContext } from './report-card-workflow-context'

/** The edits that replaced the generic save and delete routes for assessments, incidents, sanctions and lessons. */
describe('entity edit commands', () => {
  test('assessment edits keep kind and marks state, and null clears an optional field', async () => {
    const f = await createReportCardContext()
    const created = await dispatchSchoolCommand(f.service.commands, 'createAssessment', { id: 'quiz', classGroupId: 'cg1', classSubjectId: 'cs1', periodId: 'per1', title: 'Quiz', kind: AssessmentKind.Quiz, maxScore: 20, description: 'Chapter 1', startsAt: new Date('2026-02-10T09:00:00Z'), endsAt: new Date('2026-02-10T10:00:00Z') })
    expect(created).toMatchObject({ id: 'quiz', marksStatus: 'draft' })

    await dispatchSchoolCommand(f.service.commands, 'updateAssessment', { assessmentId: 'quiz', title: 'Quiz 1', maxScore: 10, description: null })
    const updated = (await f.repositories.assessments.findById('quiz'))!
    expect(updated.data).toMatchObject({ title: 'Quiz 1', maxScore: 10, kind: AssessmentKind.Quiz, marksStatus: 'draft', classGroupId: 'cg1' })
    expect(updated.description).toBeUndefined()

    // Marks state and the class are not editable here.
    await expect(dispatchSchoolCommand(f.service.commands, 'updateAssessment', { assessmentId: 'quiz', marksStatus: 'submitted' })).rejects.toThrow()
    await expect(dispatchSchoolCommand(f.service.commands, 'updateAssessment', { assessmentId: 'quiz', classGroupId: 'other' })).rejects.toThrow()

    await dispatchSchoolCommand(f.service.commands, 'removeAssessment', { assessmentId: 'quiz' })
    expect(await f.repositories.assessments.findById('quiz')).toBeUndefined()
  })

  test('lesson edits change the label and subject only', async () => {
    const f = await createReportCardContext()
    const before = (await f.repositories.lessonSessions.findById('session-0'))!
    await dispatchSchoolCommand(f.service.commands, 'updateLessonSession', { lessonSessionId: 'session-0', displayLabel: 'Algebra' })
    expect((await f.repositories.lessonSessions.findById('session-0'))!.data).toMatchObject({ displayLabel: 'Algebra', startsAt: before.startsAt, classSubjectId: 'cs1' })
    // Timing goes through rescheduleOccurrence and notes through the logbook.
    for (const field of [{ startsAt: new Date() }, { sessionNote: 'Bring calculators' }])
      await expect(dispatchSchoolCommand(f.service.commands, 'updateLessonSession', { lessonSessionId: 'session-0', ...field })).rejects.toThrow()
  })

  test('incident edits keep status and reporter; incidents and catalogue sanctions can be removed', async () => {
    const f = await createReportCardContext()
    await f.repositories.incidents.save(new Incident({ id: 'incident', schoolId: 'sch1', title: 'Late', description: 'Arrived late', date: new Date('2026-02-02'), kind: IncidentKind.MinorInfraction, reporterId: 'user1', classGroupId: 'cg1' }))
    await dispatchSchoolCommand(f.service.commands, 'updateIncident', { incidentId: 'incident', title: 'Very late', kind: IncidentKind.MajorInfraction })
    expect((await f.repositories.incidents.findById('incident'))!.data).toMatchObject({ title: 'Very late', description: 'Arrived late', kind: IncidentKind.MajorInfraction, status: 'open', reporterId: 'user1' })
    await expect(dispatchSchoolCommand(f.service.commands, 'updateIncident', { incidentId: 'incident', status: 'resolved' })).rejects.toThrow()
    await dispatchSchoolCommand(f.service.commands, 'removeIncident', { incidentId: 'incident' })
    expect(await f.repositories.incidents.findById('incident')).toBeUndefined()

    await f.repositories.disciplinaryActions.save(new DisciplinaryAction(withShortName({ id: 'detention', schoolId: 'sch1', name: 'Detention' })))
    await dispatchSchoolCommand(f.service.commands, 'removeDisciplinaryAction', { disciplinaryActionId: 'detention' })
    expect(await f.repositories.disciplinaryActions.findById('detention')).toBeUndefined()
  })
})
