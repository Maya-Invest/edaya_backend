import {
  ActorAssuranceLevel,
  AuthorizationError,
  createGuardianActorMetadata,
  createStaffActorMetadata,
  createSystemActorMetadata,
  createTeacherActorMetadata,
} from '@edaya/authorization'
import {
  AcademicPeriod,
  AcademicPeriodType,
  AcademicYear,
  ClassGroup,
  ClassSubject,
  FAMILY_FEEDBACK_RETENTION_MS,
  FamilyFeedbackCampaignStatus,
  GradeLevel,
  Guardian,
  GuardianStudentLink,
  Permission,
  StaffMember,
  StaffPermissionAssignment,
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
import { runCronJobs } from '../../../../src/capabilities/scheduling-jobs/cron-job-runner'
import { createCurriculumTestApp as createTestApp } from '../../../support/create-test-app'

const SCHOOL = 'school'

function guardianActor(guardianId: string, subjectId: string) {
  return createGuardianActorMetadata({
    schoolId: SCHOOL,
    guardianId,
    subjectId,
    requestId: `guardian-${guardianId}`,
    authenticatedAt: new Date(),
  })
}

async function seedMultiClassSchool(
  repositories: Awaited<ReturnType<typeof createTestApp>>['schoolRepositories'],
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
    name: 'T1',
    type: AcademicPeriodType.Trimester,
    startDate: new Date('2025-09-01'),
    endDate: new Date('2025-12-20'),
    isPublished: true,
  })))
  await repositories.gradeLevels.save(new GradeLevel(withShortName({ id: 'gl1', schoolId: SCHOOL, name: '6e', shortName: '6e', order: 1 })))

  // Two classes: 6e A and 6e B
  await repositories.classGroups.save(new ClassGroup(withShortName({ id: 'cg-a', schoolId: SCHOOL, academicYearId: 'ay1', gradeLevelId: 'gl1', name: '6e A' })))
  await repositories.classGroups.save(new ClassGroup(withShortName({ id: 'cg-b', schoolId: SCHOOL, academicYearId: 'ay1', gradeLevelId: 'gl1', name: '6e B' })))

  // Three subjects: Math (mandatory), French (elective), Physics (unassigned -> warning)
  await repositories.subjects.save(new Subject(withShortName({ id: 'sub-math', schoolId: SCHOOL, academicYearId: 'ay1', gradeLevelId: 'gl1', categoryId: 'cat1', name: 'Mathematics' })))
  await repositories.subjects.save(new Subject(withShortName({ id: 'sub-fr', schoolId: SCHOOL, academicYearId: 'ay1', gradeLevelId: 'gl1', categoryId: 'cat1', name: 'French' })))
  await repositories.subjects.save(new Subject(withShortName({ id: 'sub-phys', schoolId: SCHOOL, academicYearId: 'ay1', gradeLevelId: 'gl1', categoryId: 'cat1', name: 'Physics' })))

  await repositories.classSubjects.save(new ClassSubject({ id: 'cs-a-math', classGroupId: 'cg-a', subjectId: 'sub-math', coefficient: 2, isOffered: true }))
  await repositories.classSubjects.save(new ClassSubject({ id: 'cs-a-fr', classGroupId: 'cg-a', subjectId: 'sub-fr', coefficient: 2, isOffered: true }))
  await repositories.classSubjects.save(new ClassSubject({ id: 'cs-a-phys', classGroupId: 'cg-a', subjectId: 'sub-phys', coefficient: 1, isOffered: true }))
  await repositories.classSubjects.save(new ClassSubject({ id: 'cs-b-math', classGroupId: 'cg-b', subjectId: 'sub-math', coefficient: 2, isOffered: true }))

  // Two teachers: Marie teaches Math in 6e A and 6e B; Jean teaches French in 6e A. Physics has no teacher.
  await repositories.teachers.save(new Teacher({ id: 'teacher-marie', schoolId: SCHOOL, firstName: 'Marie', lastName: 'Curie', subjectId: 'subj-marie' }))
  await repositories.teachers.save(new Teacher({ id: 'teacher-jean', schoolId: SCHOOL, firstName: 'Jean', lastName: 'Dupont', subjectId: 'subj-jean' }))

  await repositories.teacherAssignments.save(new TeacherAssignment({ id: 'ta-a-math', teacherId: 'teacher-marie', academicYearId: 'ay1', kind: TeacherAssignmentKind.Subject, classSubjectId: 'cs-a-math' }))
  await repositories.teacherAssignments.save(new TeacherAssignment({ id: 'ta-a-fr', teacherId: 'teacher-jean', academicYearId: 'ay1', kind: TeacherAssignmentKind.Subject, classSubjectId: 'cs-a-fr' }))
  await repositories.teacherAssignments.save(new TeacherAssignment({ id: 'ta-b-math', teacherId: 'teacher-marie', academicYearId: 'ay1', kind: TeacherAssignmentKind.Subject, classSubjectId: 'cs-b-math' }))

  // 10 students in 6e A: all 10 take Math, only first 2 take French.
  // Guardian 1 has TWO children: stu-a-1 (in 6e A) and stu-b-1 (in 6e B) to verify deduplicated notifications.
  for (let i = 1; i <= 10; i += 1) {
    const stuId = `stu-a-${i}`
    const enrId = `enr-a-${i}`
    const guaId = `gua-${i}`
    await repositories.students.save(new Student({ id: stuId, schoolId: SCHOOL, firstName: `PupilA${i}`, lastName: 'Test' }))
    await repositories.enrollments.save(new StudentClassEnrollment({ id: enrId, studentId: stuId, classGroupId: 'cg-a', academicYearId: 'ay1', enrollmentIndex: 1, enrolledAt: new Date('2025-09-01') }))
    await repositories.subjectEnrollments.save(new StudentSubjectEnrollment({ id: `se-a-math-${i}`, studentClassEnrollmentId: enrId, classSubjectId: 'cs-a-math', enrolledAt: new Date('2025-09-01'), source: 'automatic' }))
    if (i <= 2) {
      await repositories.subjectEnrollments.save(new StudentSubjectEnrollment({ id: `se-a-fr-${i}`, studentClassEnrollmentId: enrId, classSubjectId: 'cs-a-fr', enrolledAt: new Date('2025-09-01'), source: 'explicit' }))
    }
    await repositories.guardians.save(new Guardian({ id: guaId, schoolId: SCHOOL, firstName: `Parent${i}`, lastName: 'Test', subjectId: `subj-gua-${i}` }))
    await repositories.guardianLinks.save(new GuardianStudentLink({ id: `lnk-a-${i}`, schoolId: SCHOOL, guardianId: guaId, studentId: stuId, relationship: 'parent' }))
  }

  // Co-guardian for stu-a-1
  await repositories.guardians.save(new Guardian({ id: 'gua-1b', schoolId: SCHOOL, firstName: 'CoParent1', lastName: 'Test', subjectId: 'subj-gua-1b' }))
  await repositories.guardianLinks.save(new GuardianStudentLink({ id: 'lnk-a-1b', schoolId: SCHOOL, guardianId: 'gua-1b', studentId: 'stu-a-1', relationship: 'parent' }))

  // Second child of gua-1 in 6e B taking Math
  await repositories.students.save(new Student({ id: 'stu-b-1', schoolId: SCHOOL, firstName: 'PupilB1', lastName: 'Test' }))
  await repositories.enrollments.save(new StudentClassEnrollment({ id: 'enr-b-1', studentId: 'stu-b-1', classGroupId: 'cg-b', academicYearId: 'ay1', enrollmentIndex: 1, enrolledAt: new Date('2025-09-01') }))
  await repositories.subjectEnrollments.save(new StudentSubjectEnrollment({ id: 'se-b-math-1', studentClassEnrollmentId: 'enr-b-1', classSubjectId: 'cs-b-math', enrolledAt: new Date('2025-09-01'), source: 'automatic' }))
  await repositories.guardianLinks.save(new GuardianStudentLink({ id: 'lnk-b-1', schoolId: SCHOOL, guardianId: 'gua-1', studentId: 'stu-b-1', relationship: 'parent' }))
}

describe('multi-class family feedback campaign workflow', () => {
  test('snapshots multi-class targets and subject participation, deduplicates notifications, enforces per-target moderation conflict and N>=10 threshold, publishes, and purges after 90 days', async () => {
    const notifications = new RecordingNotificationGateway()
    const fixture = await createTestApp(undefined, { notificationGateway: notifications })
    await seedMultiClassSchool(fixture.schoolRepositories)
    const staff = fixture.app.familyFeedbackWorkflow

    // 1. Create template with comments enabled
    const template = await staff.createFamilyFeedbackTemplate({
      requestId: 'tpl-1',
      id: 'tpl-custom',
      title: 'Trimester 1 Survey',
      questions: [
        { id: 'pedagogy', label: 'Clarity of teaching', order: 1 },
        { id: 'followup', label: 'Family communication', order: 2 },
      ],
      allowComment: true,
      isDefault: true,
    })

    // 2. Staff options query returns active templates and classes with counts
    const options = await fixture.app.getStaffFeedbackOptions({ academicYearId: 'ay1' })
    expect(options.templates.map(t => t.id)).toEqual(['tpl-custom'])
    expect(options.classGroups).toEqual([
      expect.objectContaining({ id: 'cg-a', name: '6e A', subjectTeacherCount: 2, activeStudentCount: 10 }),
      expect.objectContaining({ id: 'cg-b', name: '6e B', subjectTeacherCount: 1, activeStudentCount: 1 }),
    ])

    // 3. Live draft audience preview before campaign creation
    const draftPreview = await staff.previewFamilyFeedbackAudience({
      academicYearId: 'ay1',
      academicPeriodId: 'per1',
      templateId: template.id,
      classGroupIds: ['cg-a', 'cg-b'],
    })
    expect(draftPreview.classCount).toBe(2)
    expect(draftPreview.targetCount).toBe(3)
    expect(draftPreview.eligibleStudentCount).toBe(11)
    // 10 slots for 6e A Math + 2 slots for 6e A French + 1 slot for 6e B Math = 13 slots
    expect(draftPreview.eligibleSlotCount).toBe(13)
    expect(draftPreview.blockers).toEqual([])
    expect(draftPreview.warnings).toEqual([
      expect.objectContaining({ code: 'UNASSIGNED_CLASS_SUBJECT', classSubjectId: 'cs-a-phys', subjectName: 'Physics' }),
    ])

    // 4. Create & open multi-class campaign (window spans around current wall clock)
    const nowMs = Date.now()
    const opensAt = new Date(nowMs - 3 * 24 * 60 * 60 * 1000)
    const closesAt = new Date(nowMs + 11 * 24 * 60 * 60 * 1000)
    await staff.createFamilyFeedbackCampaign({
      requestId: 'camp-create',
      id: 'camp-multi',
      title: 'Campagne T1',
      academicYearId: 'ay1',
      academicPeriodId: 'per1',
      templateId: template.id,
      classGroupIds: ['cg-a', 'cg-b'],
      opensAt,
      closesAt,
    })

    const opened = await staff.openFamilyFeedbackCampaign({ requestId: 'camp-open', id: 'camp-multi' }, opensAt)
    expect(opened.status).toBe(FamilyFeedbackCampaignStatus.Open)
    expect(opened.targetCount).toBe(3)
    expect(opened.eligibleSlotCount).toBe(13)

    // Verify opened notifications are strictly deduplicated: 1 per distinct guardian (gua-1..gua-10 + gua-1b = 11 total)
    const openedNotifications = notifications.enqueued.filter(n => n.eventKey === 'family_feedback.opened')
    expect(openedNotifications).toHaveLength(11)
    const gua1Opened = openedNotifications.find(n => n.recipients[0]?.id === 'gua-1')
    // gua-1 has 3 slots across 2 children (stu-a-1 Math, stu-a-1 French, stu-b-1 Math)
    expect(gua1Opened?.variables).toMatchObject({ targetCount: '3' })
    // The closing date is written in the recipient's language, never as a raw ISO date.
    expect(gua1Opened?.variables).toMatchObject({
      closesAtLabel: expect.stringMatching(new RegExp(`^(?!\\d{4}-\\d{2}-\\d{2}$).*${closesAt.getUTCFullYear()}`)),
    })
    expect(gua1Opened?.metadata).toMatchObject({ route: '/inbox/avis' })

    const detail = await staff.getFamilyFeedbackCampaign({ id: 'camp-multi' })
    const mathATarget = detail.targets.find(t => t.classSubjectId === 'cs-a-math')!
    const frATarget = detail.targets.find(t => t.classSubjectId === 'cs-a-fr')!
    const mathBTarget = detail.targets.find(t => t.classSubjectId === 'cs-b-math')!
    expect(mathATarget.eligibleSlotCount).toBe(10)
    expect(frATarget.eligibleSlotCount).toBe(2)
    expect(mathBTarget.eligibleSlotCount).toBe(1)

    // 5. Guardian campaign list shows nested targets with progress
    const gua1Workflow = fixture.forActor(guardianActor('gua-1', 'subj-gua-1')).familyFeedbackWorkflow
    const gua1Campaigns = await gua1Workflow.listGuardianFamilyFeedbackCampaigns()
    expect(gua1Campaigns).toHaveLength(1)
    expect(gua1Campaigns[0]!.totalTargets).toBe(3)
    expect(gua1Campaigns[0]!.pendingTargets).toBe(3)
    expect(gua1Campaigns[0]!.completedTargets).toBe(0)

    // 6. All 10 guardians submit for 6e A Math (reaching N=10 threshold); only 2 submit for 6e A French (<10)
    for (let i = 1; i <= 10; i += 1) {
      const gw = fixture.forActor(guardianActor(`gua-${i}`, `subj-gua-${i}`)).familyFeedbackWorkflow
      const receipt = await gw.submitFamilyFeedbackResponse({
        requestId: `sub-math-${i}`,
        campaignId: 'camp-multi',
        targetId: mathATarget.id,
        studentId: `stu-a-${i}`,
        answers: { pedagogy: 5, followup: 4 },
        comment: i === 1 ? 'Clear explanations' : undefined,
      })
      expect(receipt.alreadyCompleted).toBe(false)
    }

    // Co-guardian race on stu-a-1 Math returns alreadyCompleted without leaking answers
    const coGuardian = fixture.forActor(guardianActor('gua-1b', 'subj-gua-1b')).familyFeedbackWorkflow
    const coReceipt = await coGuardian.submitFamilyFeedbackResponse({
      requestId: 'sub-math-co',
      campaignId: 'camp-multi',
      targetId: mathATarget.id,
      studentId: 'stu-a-1',
      answers: { pedagogy: 1, followup: 1 },
    })
    expect(coReceipt.alreadyCompleted).toBe(true)

    // Guardian 1 also submits French for stu-a-1 (leaves stu-b-1 Math open so gua-1 still gets reminder)
    await gua1Workflow.submitFamilyFeedbackResponse({
      requestId: 'sub-fr-1',
      campaignId: 'camp-multi',
      targetId: frATarget.id,
      studentId: 'stu-a-1',
      answers: { pedagogy: 4, followup: 'cannot_assess' },
      comment: 'Helpful feedback in French',
    })

    // 7. Mid-campaign reminder cron deduplicates to 1 notification per guardian with open slots
    const systemActor = createSystemActorMetadata({
      systemId: 'advanceFamilyFeedbackCampaigns',
      schoolId: SCHOOL,
      requestId: 'cron-mid',
      reason: 'Scheduled mid reminder',
    })
    const midAt = new Date(opensAt.getTime() + (closesAt.getTime() - opensAt.getTime()) / 2 + 60_000)
    await fixture.forActor(systemActor).familyFeedbackWorkflow.advanceFamilyFeedbackCampaigns(midAt)
    const reminders = notifications.enqueued.filter(n => n.eventKey === 'family_feedback.reminder')
    // Open slots remain: stu-a-2 French (gua-2), stu-b-1 Math (gua-1) -> exactly 2 guardians
    expect(reminders.map(r => r.recipients[0]?.id).sort()).toEqual(['gua-1', 'gua-2'])
    expect(reminders.find(r => r.recipients[0]?.id === 'gua-1')?.variables).toMatchObject({ pendingCount: '1' })

    // 8. Close campaign
    await staff.closeFamilyFeedbackCampaign({ requestId: 'camp-close', id: 'camp-multi' }, closesAt)

    // 9. Per-target moderation conflict check: Marie is ALSO a staff member holding FAMILY_FEEDBACK_MODERATE
    await fixture.schoolRepositories.staffMembers.save(new StaffMember({
      id: 'staff-marie',
      schoolId: SCHOOL,
      firstName: 'Marie',
      lastName: 'Curie',
      subjectId: 'subj-marie',
      isActive: true,
    }))
    await fixture.schoolRepositories.staffPermissionAssignments.save(new StaffPermissionAssignment({
      id: 'perm-marie-mod',
      schoolId: SCHOOL,
      staffId: 'staff-marie',
      academicYearId: 'ay1',
      permission: Permission.FAMILY_FEEDBACK_MODERATE,
      scopes: [{ kind: 'school' }],
    }))
    const marieAsStaff = fixture.forActor(createStaffActorMetadata({
      schoolId: SCHOOL,
      staffMemberId: 'staff-marie',
      subjectId: 'subj-marie',
      requestId: 'marie-mod',
      authenticatedAt: new Date(),
      assuranceLevel: ActorAssuranceLevel.Strong,
    })).familyFeedbackWorkflow

    // Marie CANNOT read comments or draft themes for her own Math target
    await expect(marieAsStaff.listFamilyFeedbackComments({
      campaignId: 'camp-multi',
      targetId: mathATarget.id,
    })).rejects.toBeInstanceOf(AuthorizationError)
    await expect(marieAsStaff.saveFamilyFeedbackThemeDraft({
      requestId: 'marie-self-draft',
      campaignId: 'camp-multi',
      targetId: mathATarget.id,
      themeDraft: 'Should be denied',
    })).rejects.toBeInstanceOf(AuthorizationError)

    // Marie CAN read comments and draft themes for Jean's French target!
    const jeanComments = await marieAsStaff.listFamilyFeedbackComments({
      campaignId: 'camp-multi',
      targetId: frATarget.id,
    })
    expect(jeanComments.comments).toHaveLength(1)
    expect(jeanComments.comments[0]!.comment).toBe('Helpful feedback in French')
    await marieAsStaff.saveFamilyFeedbackThemeDraft({
      requestId: 'marie-mod-jean',
      campaignId: 'camp-multi',
      targetId: frATarget.id,
      themeDraft: 'Appreciated support in French',
    })

    // Non-conflicted admin moderates Marie's Math target
    const marieComments = await staff.listFamilyFeedbackComments({
      campaignId: 'camp-multi',
      targetId: mathATarget.id,
    })
    expect(marieComments.comments).toHaveLength(1)
    expect(await fixture.schoolRepositories.familyFeedbackCommentReadAudit.count({ campaignId: 'camp-multi' })).toBe(2)
    await staff.saveFamilyFeedbackThemeDraft({
      requestId: 'admin-mod-marie',
      campaignId: 'camp-multi',
      targetId: mathATarget.id,
      themeDraft: 'Very clear explanations reported by families',
    })

    // 10. Publish campaign -> 3 snapshots saved, 1 notification per distinct teacher (Marie & Jean = 2)
    const published = await staff.publishFamilyFeedbackCampaign({ requestId: 'camp-pub', id: 'camp-multi' })
    expect(published.status).toBe(FamilyFeedbackCampaignStatus.Published)
    expect(await fixture.schoolRepositories.familyFeedbackSnapshots.count({ campaignId: 'camp-multi' })).toBe(3)

    const pubNotifications = notifications.enqueued.filter(n => n.eventKey === 'family_feedback.published')
    expect(pubNotifications).toHaveLength(2)
    expect(pubNotifications.find(n => n.recipients[0]?.id === 'teacher-marie')?.variables).toMatchObject({ targetCount: '2' })
    expect(pubNotifications.find(n => n.recipients[0]?.id === 'teacher-jean')?.variables).toMatchObject({ targetCount: '1' })

    // 11. Teacher results verify per-target N>=10 suppression
    const marieTeacherService = fixture.forActor(createTeacherActorMetadata({
      schoolId: SCHOOL,
      teacherId: 'teacher-marie',
      subjectId: 'subj-marie',
      requestId: 't-marie',
      authenticatedAt: new Date(),
    }))
    const marieResults = await marieTeacherService.listTeacherFamilyFeedbackResults({ academicYearId: 'ay1' })
    expect(marieResults).toHaveLength(2)
    const marieMathA = marieResults.find(r => r.targetId === mathATarget.id)!
    const marieMathB = marieResults.find(r => r.targetId === mathBTarget.id)!
    expect(marieMathA.overallSuppressed).toBe(false)
    expect(marieMathA.questions[0]!.distribution[5]).toBe(10)
    expect(marieMathA.themes).toBe('Very clear explanations reported by families')
    expect(marieMathB.overallSuppressed).toBe(true)

    const marieSummaries = await marieTeacherService.getTeacherFeedbackSummaries({ academicYearId: 'ay1' })
    expect(marieSummaries).toHaveLength(2)
    expect(marieSummaries.find(s => s.targetId === mathATarget.id)?.overallSuppressed).toBe(false)

    // Staff teacher targets query for teacher drawer
    const staffTeacherTargets = await fixture.app.getStaffFeedbackTeacherTargets({ teacherId: 'teacher-marie', academicYearId: 'ay1' })
    expect(staffTeacherTargets).toHaveLength(2)

    // Staff history query
    const history = await fixture.app.getStaffFeedbackHistory({ academicYearId: 'ay1', lang: 'fr' })
    expect(history.total).toBe(1)
    expect(history.items[0]).toMatchObject({
      id: 'camp-multi',
      title: 'Campagne T1',
      templateTitle: 'Trimester 1 Survey',
      classCount: 2,
      targetCount: 3,
      eligibleSlotCount: 13,
      completedSlotCount: 11,
    })

    // 12. 90-day purge deletes raw responses and clears completingGuardianId while preserving published snapshots
    const purgeAt = new Date(closesAt.getTime() + FAMILY_FEEDBACK_RETENTION_MS + 1000)
    await runCronJobs(fixture.application, {
      asOf: purgeAt,
      jobKeys: ['advanceFamilyFeedbackCampaigns'],
    })
    expect(await fixture.schoolRepositories.familyFeedbackResponses.count({ campaignId: 'camp-multi' })).toBe(0)
    const purgedSlots = await fixture.schoolRepositories.familyFeedbackSlots.list({ campaignId: 'camp-multi' })
    expect(purgedSlots.every(s => s.completingGuardianId === undefined)).toBe(true)
    // Published snapshot stays intact for teacher
    const afterPurgeResult = await marieTeacherService.getTeacherFamilyFeedbackResult({ targetId: mathATarget.id })
    expect(afterPurgeResult.overallSuppressed).toBe(false)
  })
})
