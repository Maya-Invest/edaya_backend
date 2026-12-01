import { Announcement, AnnouncementTarget, AnnouncementTargetKind, AssessmentKind, ClassGroup, DisciplinaryAction, Guardian, Incident, IncidentKind, StaffMember, Teacher, TeacherAssignmentKind, withShortName } from '@edaya/core'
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

  test('teacher profile, status and assignments change only through their commands', async () => {
    const f = await createReportCardContext()
    await f.repositories.teachers.save(new Teacher({ id: 'teacher', schoolId: 'sch1', firstName: 'Ada', lastName: 'Lovelace', email: 'ada@example.com', subjectId: 'teacher-subject' }))
    await dispatchSchoolCommand(f.service.commands, 'updateTeacherProfile', { teacherId: 'teacher', lastName: 'King', email: null })
    expect((await f.repositories.teachers.findById('teacher'))!.data).toMatchObject({ firstName: 'Ada', lastName: 'King', subjectId: 'teacher-subject' })
    expect((await f.repositories.teachers.findById('teacher'))!.email).toBeUndefined()
    // The account link is not editable here.
    await expect(dispatchSchoolCommand(f.service.commands, 'updateTeacherProfile', { teacherId: 'teacher', subjectId: 'someone-else' })).rejects.toThrow()

    await dispatchSchoolCommand(f.service.commands, 'updateTeacherStatus', { teacherId: 'teacher', isActive: false })
    expect((await f.repositories.teachers.findById('teacher'))!.isActive).toBe(false)

    const assignment = { id: 'assignment', teacherId: 'teacher', academicYearId: 'ay1', kind: TeacherAssignmentKind.Subject, classGroupId: 'cg1', classSubjectId: 'cs1' }
    await dispatchSchoolCommand(f.service.commands, 'assignTeacher', assignment)
    const created = (await f.repositories.teacherAssignments.findById('assignment'))!
    await dispatchSchoolCommand(f.service.commands, 'assignTeacher', { ...assignment, responsibility: 'Lead' })
    expect((await f.repositories.teacherAssignments.findById('assignment'))!.data).toMatchObject({ responsibility: 'Lead', createdAt: created.createdAt })
    await dispatchSchoolCommand(f.service.commands, 'removeTeacherAssignment', { teacherAssignmentId: 'assignment' })
    expect(await f.repositories.teacherAssignments.findById('assignment')).toBeUndefined()
    await dispatchSchoolCommand(f.service.commands, 'removeTeacher', { teacherId: 'teacher' })
    expect(await f.repositories.teachers.findById('teacher')).toBeUndefined()
  })

  test('staff, guardians and empty classes are removed by command; a class with history is refused', async () => {
    const f = await createReportCardContext()
    await f.repositories.staffMembers.save(new StaffMember({ id: 'clerk', schoolId: 'sch1', firstName: 'Office', lastName: 'Clerk' }))
    await dispatchSchoolCommand(f.service.commands, 'assignStaff', { id: 'clerk-cg1', staffId: 'clerk', academicYearId: 'ay1', classGroupId: 'cg1', responsibility: 'Support' })
    await dispatchSchoolCommand(f.service.commands, 'removeStaffAssignment', { staffAssignmentId: 'clerk-cg1' })
    expect(await f.repositories.staffAssignments.findById('clerk-cg1')).toBeUndefined()
    await dispatchSchoolCommand(f.service.commands, 'removeStaffMember', { staffId: 'clerk' })
    expect(await f.repositories.staffMembers.findById('clerk')).toBeUndefined()

    await f.repositories.guardians.save(new Guardian({ id: 'spare-guardian', schoolId: 'sch1', firstName: 'Spare', lastName: 'Guardian' }))
    await dispatchSchoolCommand(f.service.commands, 'removeGuardian', { guardianId: 'spare-guardian' })
    expect(await f.repositories.guardians.findById('spare-guardian')).toBeUndefined()

    const group = (await f.repositories.classGroups.findById('cg1'))!
    await f.repositories.classGroups.save(new ClassGroup(withShortName({ ...group.data, id: 'empty-class', name: 'Empty class' })))
    await dispatchSchoolCommand(f.service.commands, 'removeClassGroup', { classGroupId: 'empty-class' })
    expect(await f.repositories.classGroups.findById('empty-class')).toBeUndefined()
    await expect(dispatchSchoolCommand(f.service.commands, 'removeClassGroup', { classGroupId: 'cg1' })).rejects.toMatchObject({ code: 'CLASS_GROUP_HAS_DEPENDENCIES' })
  })

  test('announcement edits keep status; announcements and targets are removed by command', async () => {
    const f = await createReportCardContext()
    await f.repositories.announcements.save(new Announcement({ id: 'news', schoolId: 'sch1', title: 'News', content: 'Draft', expiresAt: new Date('2027-01-01') }))
    await f.repositories.announcementTargets.save(new AnnouncementTarget({ id: 'news-school', announcementId: 'news', targetKind: AnnouncementTargetKind.School }))
    const draft = (await f.repositories.announcements.findById('news'))!
    await dispatchSchoolCommand(f.service.commands, 'updateAnnouncement', { announcementId: 'news', content: 'Final text', expiresAt: null })
    const updated = (await f.repositories.announcements.findById('news'))!
    expect(updated.data).toMatchObject({ title: 'News', content: 'Final text', status: draft.status })
    expect(updated.expiresAt).toBeUndefined()
    await expect(dispatchSchoolCommand(f.service.commands, 'updateAnnouncement', { announcementId: 'news', status: 'published' })).rejects.toThrow()
    await dispatchSchoolCommand(f.service.commands, 'removeAnnouncementTarget', { announcementTargetId: 'news-school' })
    expect(await f.repositories.announcementTargets.findById('news-school')).toBeUndefined()
    await dispatchSchoolCommand(f.service.commands, 'removeAnnouncement', { announcementId: 'news' })
    expect(await f.repositories.announcements.findById('news')).toBeUndefined()
  })
})
