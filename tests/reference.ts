import {
  employee,
  staffChange,
  responsibility,
  staffQuery,
  memberQuery,
} from './staff-management'
import { academicReference } from './academic-reference'
import { onboardingReference } from './onboarding-reference'
import { conversationReference } from './conversation-reference'
import { timetableReference } from './timetable-reference'
import { createStudentTransitionContext } from '../../edaya_backend/package/domain-service/tests/services/workflows/student-workflow-context'
import {
  closeServiceTestDatabases,
  resetServiceTestDatabases,
} from '../../edaya_backend/package/domain-service/tests/support/database-pool'
import assert from 'node:assert/strict'
import {
  createGuardianActorMetadata,
  createTeacherActorMetadata,
  describeActionGrants,
} from '../../edaya_backend/package/domain-authorization/src/index'
import { child, edit, parent } from './registration'
import { teacherInput, teacherChange, homeroom } from './teachers'

assert.equal(process.env.NODE_ENV, 'test')
try {
  const ctx = await createStudentTransitionContext({ activeEnrollmentId: '' })
  const placed = await ctx.service.studentWorkflow.enrollStudent({
    studentId: 'stu1',
    id: 'e1',
    classGroupId: 'cg1',
    enrolledAt: new Date('2026-01-10'),
    createdAt: new Date('2026-01-10'),
  })
  const schoolId = 'sch1'
  const counts = await ctx.service.getAppShellCounts({
    schoolId,
    classGroupIds: ['cg1', 'cg2'],
  })
  const dashboard = await ctx.service.getSchoolOverview({
    schoolId,
    academicYearId: 'ay1',
    referenceDate: new Date('2026-01-12'),
  })
  const directory = await ctx.service.getStudentDirectory({
    q: 'love',
    sort: 'name',
    limit: 1,
  })
  const roster = await ctx.service.getClassRosterMemberIds({
    classGroupId: 'cg1',
  })
  const next = await ctx.service.studentWorkflow.promoteStudent({
    enrollmentId: 'e1',
    nextEnrollmentId: 'e2',
    nextClassGroupId: 'cg2',
    effectiveAt: new Date('2026-07-01'),
  })
  const closed = await ctx.repositories.enrollments.findById('e1')
  assert.ok(placed.data && next.data && closed.data)
  const promoted = await ctx.service.getStudentDirectory({
    view: 'class-roster',
    classGroupId: 'cg2',
  })
  const people = ctx.service.studentWorkflow
  const created = await people.registerStudent({
    ...child,
    createdAt: new Date(child.createdAt),
    birthDate: new Date(child.birthDate),
  })
  const updated = await people.updateStudentProfile(edit)
  const status = await people.updateStudentStatus({
    studentId: child.id,
    status: 'graduated',
  })
  const guardian = await people.registerGuardian({
    ...parent,
    createdAt: new Date(parent.createdAt),
  })
  const profiles = {
    child: await ctx.service.getStudentProfile({ studentId: child.id }),
    guardian: await ctx.service.getGuardianProfile({ guardianId: parent.id }),
    missingGuardian: await ctx.service.getGuardianProfile({
      guardianId: 'missing',
    }),
    directory: await ctx.service.getPeopleDirectory('guardians', {
      q: 'jo@example.com',
      sort: 'name',
      limit: 1,
    }),
  }
  const effectiveAt = new Date('2026-07-01')
  const julyEnd = new Date('2026-07-31')
  const graduated = await people.graduateStudent({
    enrollmentId: 'e2',
    effectiveAt: julyEnd,
    notes: ' Completed ',
  })
  const studentId = 'stu-transfer'
  await people.registerStudent({
    id: studentId,
    schoolId,
    requestId: studentId,
    firstName: 'Mat',
    lastName: 'Example',
  })
  await people.enrollStudent({
    studentId,
    id: 'first',
    classGroupId: 'cg1',
    enrolledAt: new Date('2026-01-10'),
    createdAt: new Date('2026-01-10'),
  })
  const transferred = await people.transferStudent({
    enrollmentId: 'first',
    nextEnrollmentId: 'second',
    nextClassGroupId: 'cg2',
    effectiveAt,
  })
  const completed = await people.closeEnrollment({
    enrollmentId: 'second',
    endedAt: julyEnd,
    endReason: 'completed',
  })
  const decided = await people.recordProgressionDecision({
    enrollmentId: 'second',
    decision: 'retained',
    decidedAt: julyEnd,
    notes: ' New term ',
  })
  const history = await ctx.service.getStudentPlacementHistory({ studentId })
  const account = 'guardian-account'
  await ctx.repositories.guardians.save(
    guardian.copyWith({ subjectId: account }),
  )
  await people.linkGuardianToStudent({
    id: 'family-link',
    guardianId: guardian.id,
    studentId: 'stu1',
  })
  const family = ctx.forActor(
    createGuardianActorMetadata({
      schoolId,
      academicYearId: 'ay1',
      subjectId: account,
      guardianId: guardian.id,
      requestId: 'home',
      authenticatedAt: new Date(),
    }),
  )
  const familyHome = await family.getGuardianHome({
    studentId: 'stu1',
    academicYearId: 'ay1',
    classGroupId: 'cg1',
    day: '2026-01-11',
  })
  const setup = ctx.service.setupWorkflow
  const registered = await setup.registerTeacher({
    ...teacherInput,
    createdAt: new Date(teacherInput.createdAt),
  })
  const teacherUpdated = await setup.updateTeacherProfile(teacherChange)
  const assignment = await setup.assignTeacher(homeroom)
  const teacherPage = await ctx.service.getPeopleDirectory('teachers', {
    sort: 'assignments',
    status: 'active',
    q: 'teach-001',
  })
  const teacherAccount = 't-account'
  await ctx.repositories.teachers.save(
    (await ctx.repositories.teachers.findById(teacherInput.id)).copyWith({
      subjectId: teacherAccount,
    }),
  )
  const teacherActor = createTeacherActorMetadata({
    schoolId,
    academicYearId: 'ay1',
    subjectId: teacherAccount,
    teacherId: teacherInput.id,
    requestId: 'grants',
    authenticatedAt: new Date(),
  })
  const teacherGrants = await describeActionGrants(
    teacherActor,
    ctx.repositories,
  )
  const member = await setup.registerStaffMember({
    ...employee,
    createdAt: new Date(employee.createdAt),
  })
  const edited = await setup.updateStaffMemberProfile(staffChange)
  const room = await setup.assignStaffToClass({
    ...responsibility,
    createdAt: new Date(responsibility.createdAt),
  })
  const staff = {
    member: member.data,
    edited: edited.data,
    assignment: room.data,
    page: await ctx.service.getPeopleDirectory('staffMembers', staffQuery),
    profile: await ctx.service.getStaffProfile(memberQuery),
    missing: await ctx.service.getStaffProfile({
      ...memberQuery,
      staffId: 'missing',
    }),
  }
  console.log(
    JSON.stringify({
      records: [placed.data, next.data, closed.data],
      counts,
      dashboard,
      directory,
      roster,
      promoted,
      familyHome,
      calendar: await timetableReference(),
      onboarding: await onboardingReference(),
      academic: await academicReference(),
      conversations: await conversationReference(),
      staff,
      teachers: {
        registered: registered.data,
        updated: teacherUpdated.data,
        assignment: assignment.data,
        page: teacherPage,
        grants: teacherGrants,
      },
      transitions: {
        graduated: graduated.data,
        transferred: transferred.data,
        completed: completed.data,
        decided: decided.data,
        history,
      },
      registration: {
        profiles,
        created: created.data,
        updated: updated.data,
        status: status.data,
        guardian: guardian.data,
      },
    }),
  )
} finally {
  await resetServiceTestDatabases()
  await closeServiceTestDatabases()
}
