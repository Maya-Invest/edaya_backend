import { createGuardianActorMetadata } from '@edaya/authorization'
import {
  AcademicYear,
  ClassGroup,
  ClassSubject,
  FAMILY_FEEDBACK_FAILURES,
  GradeLevel,
  Guardian,
  GuardianStudentLink,
  Student,
  StudentClassEnrollment,
  StudentSubjectEnrollment,
  Subject,
  Teacher,
  TeacherAssignment,
  TeacherAssignmentKind,
  withShortName,
} from '@edaya/core'
import { describe, expect, test } from 'bun:test'
import { createCurriculumTestApp as createTestApp } from '../../../support/create-test-app'

const SCHOOL = 'school'

async function seedMinimalClass(repositories: Awaited<ReturnType<typeof createTestApp>>['schoolRepositories']) {
  await repositories.academicYears.save(new AcademicYear(withShortName({
    id: 'ay1',
    schoolId: SCHOOL,
    name: '2025-2026',
    startDate: new Date('2025-09-01'),
    endDate: new Date('2026-06-30'),
    status: 'published',
  })))
  await repositories.gradeLevels.save(new GradeLevel(withShortName({ id: 'gl1', schoolId: SCHOOL, name: '6e', shortName: '6e', order: 1 })))
  await repositories.classGroups.save(new ClassGroup(withShortName({ id: 'cg1', schoolId: SCHOOL, academicYearId: 'ay1', gradeLevelId: 'gl1', name: '6e A' })))
  await repositories.subjects.save(new Subject(withShortName({ id: 'sub1', schoolId: SCHOOL, academicYearId: 'ay1', gradeLevelId: 'gl1', categoryId: 'cat1', name: 'Mathematics' })))
  await repositories.classSubjects.save(new ClassSubject({ id: 'cs1', classGroupId: 'cg1', subjectId: 'sub1', coefficient: 1, isOffered: true }))
  await repositories.teachers.save(new Teacher({ id: 't1', schoolId: SCHOOL, firstName: 'Marie', lastName: 'Curie', subjectId: 'sub-t1' }))
  await repositories.teacherAssignments.save(new TeacherAssignment({ id: 'ta1', teacherId: 't1', academicYearId: 'ay1', kind: TeacherAssignmentKind.Subject, classSubjectId: 'cs1' }))
  await repositories.students.save(new Student({ id: 'stu1', schoolId: SCHOOL, firstName: 'Ada', lastName: 'Lovelace' }))
  await repositories.enrollments.save(new StudentClassEnrollment({ id: 'enr1', studentId: 'stu1', classGroupId: 'cg1', academicYearId: 'ay1', enrollmentIndex: 1, enrolledAt: new Date('2025-09-01') }))
  await repositories.subjectEnrollments.save(new StudentSubjectEnrollment({ id: 'se1', studentClassEnrollmentId: 'enr1', classSubjectId: 'cs1', enrolledAt: new Date('2025-09-01'), source: 'automatic' }))
  await repositories.guardians.save(new Guardian({ id: 'g1', schoolId: SCHOOL, firstName: 'Anne', lastName: 'Lovelace', subjectId: 'sub-g1' }))
  await repositories.guardianLinks.save(new GuardianStudentLink({ id: 'lnk1', schoolId: SCHOOL, guardianId: 'g1', studentId: 'stu1', relationship: 'parent' }))
}

describe('family feedback template lifecycle', () => {
  test('enforces single default flag, guards archive while referenced by drafts, and freezes snapshot on open', async () => {
    const fixture = await createTestApp()
    await seedMinimalClass(fixture.schoolRepositories)
    const workflow = fixture.app.familyFeedbackWorkflow

    const first = await workflow.createFamilyFeedbackTemplate({
      requestId: 'tpl-create-1',
      id: 'tpl-1',
      title: 'Standard Questionnaire',
      description: 'Four school-family items',
      questions: [
        { id: 'communication', label: 'Communication quality', order: 1 },
        { id: 'clarity', label: 'Clarity of expectations', order: 2 },
      ],
      allowComment: false,
      isDefault: true,
    })
    expect(first.isDefault).toBe(true)
    expect(first.questions).toHaveLength(2)

    const second = await workflow.createFamilyFeedbackTemplate({
      requestId: 'tpl-create-2',
      id: 'tpl-2',
      title: 'Extended Questionnaire',
      questions: [{ id: 'overall', label: 'Overall satisfaction', order: 1 }],
      allowComment: true,
      isDefault: true,
    })
    expect(second.isDefault).toBe(true)

    const reloadedFirst = await workflow.getFamilyFeedbackTemplate({ id: 'tpl-1' })
    expect(reloadedFirst.isDefault).toBe(false)

    const campaign = await workflow.createFamilyFeedbackCampaign({
      requestId: 'camp-create-1',
      id: 'camp-1',
      title: 'Term 1 Feedback',
      academicYearId: 'ay1',
      templateId: 'tpl-1',
      classGroupIds: ['cg1'],
    })
    expect(campaign.templateTitle).toBe('Standard Questionnaire')
    expect(campaign.allowComment).toBe(false)

    // Cannot archive a template referenced by a draft campaign
    await expect(workflow.archiveFamilyFeedbackTemplate({
      requestId: 'tpl-archive-blocked',
      id: 'tpl-1',
    })).rejects.toMatchObject({ code: FAMILY_FEEDBACK_FAILURES.TEMPLATE_IN_USE })

    // Open campaign — freezes template snapshot
    await workflow.openFamilyFeedbackCampaign({ requestId: 'camp-open-1', id: 'camp-1' })

    // Edit template after open — must NOT affect the live campaign snapshot
    await workflow.updateFamilyFeedbackTemplate({
      requestId: 'tpl-edit-after-open',
      id: 'tpl-1',
      title: 'Renamed Template v2',
      allowComment: true,
      questions: [
        { id: 'new_question', label: 'Completely replaced question', order: 1 },
      ],
    })

    const detail = await workflow.getFamilyFeedbackCampaign({ id: 'camp-1' })
    expect(detail.templateSnapshot?.title).toBe('Standard Questionnaire')
    expect(detail.templateSnapshot?.allowComment).toBe(false)
    expect(detail.templateSnapshot?.questions.map(q => q.id)).toEqual(['communication', 'clarity'])

    // Guardian still sees the frozen questions and comments remain disabled
    const guardianWorkflow = fixture.forActor(createGuardianActorMetadata({
      schoolId: SCHOOL,
      guardianId: 'g1',
      subjectId: 'sub-g1',
      requestId: 'g-read',
      authenticatedAt: new Date(),
    })).familyFeedbackWorkflow

    const targetId = detail.targets[0]!.id
    const questionnaire = await guardianWorkflow.getGuardianFamilyFeedbackQuestionnaire({
      campaignId: 'camp-1',
      targetId,
      studentId: 'stu1',
      locale: 'en',
    })
    expect(questionnaire.allowComment).toBe(false)
    expect(questionnaire.questions?.map(q => q.id)).toEqual(['communication', 'clarity'])

    // Archiving tpl-1 is now allowed because camp-1 is open (snapshot frozen), not draft/scheduled
    const archived = await workflow.archiveFamilyFeedbackTemplate({
      requestId: 'tpl-archive-ok',
      id: 'tpl-1',
    })
    expect(archived.archivedAt).toBeDefined()
    expect((await workflow.listFamilyFeedbackTemplates()).map(t => t.id)).toEqual(['tpl-2'])
    expect((await workflow.listFamilyFeedbackTemplates({ includeArchived: true })).map(t => t.id)).toEqual(['tpl-2', 'tpl-1'])

    // Archived templates cannot be edited or used for new campaigns
    await expect(workflow.updateFamilyFeedbackTemplate({
      requestId: 'tpl-edit-archived',
      id: 'tpl-1',
      title: 'Should fail',
    })).rejects.toMatchObject({ code: FAMILY_FEEDBACK_FAILURES.LIFECYCLE_INVALID })

    await expect(workflow.createFamilyFeedbackCampaign({
      requestId: 'camp-archived-tpl',
      title: 'Cannot use archived',
      academicYearId: 'ay1',
      templateId: 'tpl-1',
      classGroupIds: ['cg1'],
    })).rejects.toMatchObject({ code: FAMILY_FEEDBACK_FAILURES.TEMPLATE_INVALID })
  })
})
