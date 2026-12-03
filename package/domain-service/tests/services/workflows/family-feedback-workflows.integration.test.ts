import {
  AuthorizationError,
  createGuardianActorMetadata,
  createSystemActorMetadata,
  createTeacherActorMetadata,
} from '@edaya/authorization'
import {
  AcademicPeriod,
  AcademicPeriodType,
  AcademicYear,
  ClassGroup,
  ClassSubject,
  createDefaultFamilyFeedbackTemplate,
  EnrollmentEndReason,
  FAMILY_FEEDBACK_FAILURES,
  FAMILY_FEEDBACK_PURGE_WARN_MS,
  FAMILY_FEEDBACK_RETENTION_MS,
  FamilyFeedbackCampaignStatus,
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
import { RecordingNotificationGateway } from '@edaya/core/testing'
import { describe, expect, test } from 'bun:test'
import { createCurriculumTestApp as createTestApp } from '../../support/create-test-app'

const SCHOOL = 'school'
const DEFAULT_ANSWERS = {
  communication: 5 as const,
  clarity: 4 as const,
  support: 3 as const,
  student_experience: 2 as const,
}

function guardianActor(guardianId: string, subjectId: string) {
  return createGuardianActorMetadata({
    schoolId: SCHOOL,
    guardianId,
    subjectId,
    requestId: `guardian-${guardianId}`,
    authenticatedAt: new Date(),
  })
}

async function seedSchoolWithStudents(
  repositories: Awaited<ReturnType<typeof createTestApp>>['schoolRepositories'],
  studentCount = 2,
) {
  await repositories.academicYears.save(new AcademicYear(withShortName({
    id: 'ay1',
    schoolId: SCHOOL,
    name: '2025-2026',
    startDate: new Date('2025-09-01'),
    endDate: new Date('2026-06-30'),
    status: 'published',
  })))
  await repositories.academicPeriods.save(new AcademicPeriod(withShortName({
    id: 'per1',
    schoolId: SCHOOL,
    academicYearId: 'ay1',
    name: 'T2',
    type: AcademicPeriodType.Trimester,
    startDate: new Date('2026-01-01'),
    endDate: new Date('2026-03-31'),
    isPublished: true,
  })))
  await repositories.gradeLevels.save(new GradeLevel(withShortName({ id: 'grade1', schoolId: SCHOOL, name: 'CM1', shortName: 'CM1', order: 1 })))
  await repositories.classGroups.save(new ClassGroup(withShortName({ id: 'cg1', schoolId: SCHOOL, academicYearId: 'ay1', gradeLevelId: 'grade1', name: 'CM1 A' })))
  await repositories.subjects.save(new Subject(withShortName({ categoryId: 'test-category', gradeLevelId: 'grade1', academicYearId: 'ay1', id: 'math', schoolId: SCHOOL, name: 'Mathematics' })))
  await repositories.classSubjects.save(new ClassSubject({ id: 'cs1', classGroupId: 'cg1', subjectId: 'math', coefficient: 1, isOffered: true }))
  await repositories.teachers.save(new Teacher({
    id: 'teacher1',
    schoolId: SCHOOL,
    firstName: 'Marie',
    lastName: 'Curie',
    subjectId: 'teacher-subject',
  }))
  await repositories.teacherAssignments.save(new TeacherAssignment({
    id: 'ta1',
    teacherId: 'teacher1',
    academicYearId: 'ay1',
    kind: TeacherAssignmentKind.Subject,
    classSubjectId: 'cs1',
  }))
  await repositories.familyFeedbackTemplates.save(createDefaultFamilyFeedbackTemplate(SCHOOL, 'tpl-default'))

  for (let index = 1; index <= studentCount; index += 1) {
    const studentId = `stu${index}`
    const guardianId = `gua${index}`
    await repositories.students.save(new Student({
      id: studentId,
      schoolId: SCHOOL,
      firstName: `Student${index}`,
      lastName: 'Ada',
    }))
    await repositories.enrollments.save(new StudentClassEnrollment({
      id: `enr${index}`,
      studentId,
      classGroupId: 'cg1',
      academicYearId: 'ay1',
      enrollmentIndex: 1,
      enrolledAt: new Date('2025-09-01'),
    }))
    await repositories.subjectEnrollments.save(new StudentSubjectEnrollment({
      id: `se${index}`,
      studentClassEnrollmentId: `enr${index}`,
      classSubjectId: 'cs1',
      enrolledAt: new Date('2025-09-01'),
      source: 'automatic',
    }))
    await repositories.guardians.save(new Guardian({
      id: guardianId,
      schoolId: SCHOOL,
      firstName: `Parent${index}`,
      lastName: 'Ada',
      subjectId: `gua-subject-${index}`,
    }))
    await repositories.guardianLinks.save(new GuardianStudentLink({
      id: `link${index}`,
      schoolId: SCHOOL,
      guardianId,
      studentId,
      relationship: 'parent',
    }))
  }
}

describe('FamilyFeedbackServiceWorkflow', () => {
  test('opens a campaign with comments disabled by default, rejects free-text comments, and enforces enrollment revocation', async () => {
    const fixture = await createTestApp()
    await seedSchoolWithStudents(fixture.schoolRepositories, 2)
    const staff = fixture.app.familyFeedbackWorkflow

    const created = await staff.createFamilyFeedbackCampaign({
      requestId: 'ff-create',
      id: 'camp1',
      title: 'T2 Family Survey',
      academicYearId: 'ay1',
      academicPeriodId: 'per1',
      templateId: 'tpl-default',
      classGroupIds: ['cg1'],
    })
    expect(created.status).toBe(FamilyFeedbackCampaignStatus.Draft)
    expect(created.allowComment).toBe(false)

    const opened = await staff.openFamilyFeedbackCampaign({ requestId: 'ff-open', id: 'camp1' })
    expect(opened.status).toBe(FamilyFeedbackCampaignStatus.Open)

    const detail = await staff.getFamilyFeedbackCampaign({ id: 'camp1' })
    const targetId = detail.targets[0]!.id

    const firstGuardian = fixture.forActor(guardianActor('gua1', 'gua-subject-1')).familyFeedbackWorkflow

    // Rejects comment when template has allowComment = false
    await expect(firstGuardian.submitFamilyFeedbackResponse({
      requestId: 'ff-comment-rejected',
      campaignId: 'camp1',
      targetId,
      studentId: 'stu1',
      answers: DEFAULT_ANSWERS,
      comment: 'Should fail because comments are off',
    })).rejects.toMatchObject({ code: FAMILY_FEEDBACK_FAILURES.COMMENTS_DISABLED })

    const receipt = await firstGuardian.submitFamilyFeedbackResponse({
      requestId: 'ff-submit-1',
      campaignId: 'camp1',
      targetId,
      studentId: 'stu1',
      answers: DEFAULT_ANSWERS,
    })
    expect(receipt).toMatchObject({
      campaignId: 'camp1',
      targetId,
      studentId: 'stu1',
      status: 'completed',
      alreadyCompleted: false,
    })

    // Idempotent replay
    const replay = await firstGuardian.submitFamilyFeedbackResponse({
      requestId: 'ff-submit-1',
      campaignId: 'camp1',
      targetId,
      studentId: 'stu1',
      answers: DEFAULT_ANSWERS,
    })
    expect(replay.alreadyCompleted).toBe(false)

    // Revoke stu2 enrollment -> guardian2 sees revoked slot and cannot submit
    const enr2 = (await fixture.schoolRepositories.enrollments.findById('enr2'))!
    await fixture.schoolRepositories.enrollments.save(enr2.close({
      endedAt: new Date('2026-02-01'),
      endReason: EnrollmentEndReason.Transferred,
      closedBy: 'admin',
    }))
    const secondGuardian = fixture.forActor(guardianActor('gua2', 'gua-subject-2')).familyFeedbackWorkflow
    const revokedView = await secondGuardian.getGuardianFamilyFeedbackQuestionnaire({
      campaignId: 'camp1',
      targetId,
      studentId: 'stu2',
      locale: 'en',
    })
    expect(revokedView.slotState).toBe('revoked')
    expect(revokedView.questions).toBeUndefined()
    await expect(secondGuardian.submitFamilyFeedbackResponse({
      requestId: 'ff-submit-revoked',
      campaignId: 'camp1',
      targetId,
      studentId: 'stu2',
      answers: DEFAULT_ANSWERS,
    })).rejects.toMatchObject({ code: FAMILY_FEEDBACK_FAILURES.ELIGIBILITY_DENIED })

    // Close and publish
    await staff.closeFamilyFeedbackCampaign({ requestId: 'ff-close', id: 'camp1' })
    const review = await staff.getFamilyFeedbackAggregateReview({ campaignId: 'camp1', targetId })
    expect(review.targets[0]!.overallSuppressed).toBe(true)
    expect(review.targets[0]!.completedSlotCount).toBe(1)

    await staff.publishFamilyFeedbackCampaign({ requestId: 'ff-publish', id: 'camp1' })
    const teacherWorkflow = fixture.forActor(createTeacherActorMetadata({
      schoolId: SCHOOL,
      teacherId: 'teacher1',
      subjectId: 'teacher-subject',
      requestId: 't-read',
      authenticatedAt: new Date(),
    })).familyFeedbackWorkflow
    const result = await teacherWorkflow.getTeacherFamilyFeedbackResult({ targetId })
    expect(result.overallSuppressed).toBe(true)
    expect(result.questions[0]!.questionLabel).toBe('Communication avec la famille')

    // Other teacher cannot view this target result
    const otherTeacher = fixture.forActor(createTeacherActorMetadata({
      schoolId: SCHOOL,
      teacherId: 'teacher-other',
      subjectId: 'teacher-other-subject',
      requestId: 't-other',
      authenticatedAt: new Date(),
    })).familyFeedbackWorkflow
    await expect(otherTeacher.getTeacherFamilyFeedbackResult({ targetId })).rejects.toBeInstanceOf(AuthorizationError)
  })

  test('schedules, auto-opens, auto-closes, warns before retention purge, and archives cleanly', async () => {
    const notifications = new RecordingNotificationGateway()
    const fixture = await createTestApp(undefined, { notificationGateway: notifications })
    await seedSchoolWithStudents(fixture.schoolRepositories, 1)
    const staff = fixture.app.familyFeedbackWorkflow
    const opensAt = new Date('2026-02-01T08:00:00.000Z')
    const closesAt = new Date('2026-02-10T18:00:00.000Z')

    await staff.createFamilyFeedbackCampaign({
      requestId: 'sched-create',
      id: 'camp-sched',
      title: 'Scheduled Survey',
      academicYearId: 'ay1',
      templateId: 'tpl-default',
      classGroupIds: ['cg1'],
      opensAt,
      closesAt,
    })
    const scheduled = await staff.scheduleFamilyFeedbackCampaign({ requestId: 'sched-run', id: 'camp-sched' })
    expect(scheduled.status).toBe(FamilyFeedbackCampaignStatus.Scheduled)

    const systemWorkflow = fixture.forActor(createSystemActorMetadata({
      systemId: 'advanceFamilyFeedbackCampaigns',
      schoolId: SCHOOL,
      requestId: 'cron-runner',
      reason: 'Advance scheduled campaign',
    })).familyFeedbackWorkflow

    await systemWorkflow.advanceFamilyFeedbackCampaigns(opensAt)
    expect((await staff.getFamilyFeedbackCampaign({ id: 'camp-sched' })).status).toBe(FamilyFeedbackCampaignStatus.Open)

    await systemWorkflow.advanceFamilyFeedbackCampaigns(closesAt)
    expect((await staff.getFamilyFeedbackCampaign({ id: 'camp-sched' })).status).toBe(FamilyFeedbackCampaignStatus.Closed)

    const warnAt = new Date(closesAt.getTime() + FAMILY_FEEDBACK_RETENTION_MS - FAMILY_FEEDBACK_PURGE_WARN_MS + 1000)
    await systemWorkflow.advanceFamilyFeedbackCampaigns(warnAt)
    expect(notifications.enqueued.some(n => n.eventKey === 'family_feedback.purge_reminder')).toBe(true)
    // Campaign dates are written in the recipient's language, never as raw ISO dates.
    expect(notifications.enqueued.find(n => n.eventKey === 'family_feedback.purge_reminder')?.variables).toMatchObject({
      purgeAtLabel: expect.stringMatching(/^(?!\d{4}-\d{2}-\d{2}$).*2026/),
    })

    await staff.publishFamilyFeedbackCampaign({ requestId: 'sched-pub', id: 'camp-sched' })
    const archived = await staff.archiveFamilyFeedbackCampaign({ requestId: 'sched-arch', id: 'camp-sched' })
    expect(archived.status).toBe(FamilyFeedbackCampaignStatus.Archived)
  })
})
