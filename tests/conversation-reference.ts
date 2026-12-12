import {
  ActorAssuranceLevel,
  createGuardianActorMetadata,
  createTeacherActorMetadata,
  createStaffActorMetadata,
} from '../../edaya_backend/package/domain-authorization/src/index'
import {
  Teacher,
  TeacherAssignment,
  TeacherAssignmentKind,
  StaffMember,
  StaffPermissionAssignment,
  Permission,
} from '../../edaya_backend/package/domain-core/src/index'
import { createReportCardContext } from '../../edaya_backend/package/domain-service/tests/services/workflows/report-card-workflow-context'

export async function conversationReference() {
  const f = await createReportCardContext()
  const r = f.repositories
  const schoolId = 'sch1',
    academicYearId = 'ay1',
    studentId = 'stu1',
    classGroupId = 'cg1',
    guardianId = 'gua1',
    teacherId = 'teacher1'
  const actor = {
    schoolId,
    academicYearId,
    authenticatedAt: new Date(),
    assuranceLevel: ActorAssuranceLevel.Verified,
    requestId: 'threads',
  }
  await r.teachers.save(
    new Teacher({
      schoolId,
      id: teacherId,
      firstName: 'Jules',
      lastName: 'Cole',
      subjectId: 't-account',
    }),
  )
  for (const kind of [
    TeacherAssignmentKind.Subject,
    TeacherAssignmentKind.Homeroom,
  ]) {
    await r.teacherAssignments.save(
      new TeacherAssignment({
        id: kind,
        teacherId,
        academicYearId,
        kind,
        classGroupId,
        classSubjectId:
          kind === TeacherAssignmentKind.Subject ? 'cs1' : undefined,
      }),
    )
  }
  await r.staffMembers.save(
    new StaffMember({
      id: 'office',
      schoolId,
      firstName: 'Office',
      lastName: 'Staff',
      subjectId: 'office-account',
    }),
  )
  for (const permission of [
    Permission.SCHOOL_MESSAGES_READ,
    Permission.SCHOOL_MESSAGES_REPLY,
    Permission.TEACHER_MESSAGES_REVIEW,
  ]) {
    await r.staffPermissionAssignments.save(
      new StaffPermissionAssignment({
        id: permission,
        schoolId,
        staffId: 'office',
        academicYearId,
        permission,
        scopes: [{ kind: 'school' }],
      }),
    )
  }
  const staff = f.forActor(
    createStaffActorMetadata({
      ...actor,
      staffMemberId: 'office',
      subjectId: 'office-account',
    }),
  )
  const teacher = f.forActor(
    createTeacherActorMetadata({ ...actor, teacherId, subjectId: 't-account' }),
  )
  const family = f.forActor(
    createGuardianActorMetadata({
      ...actor,
      guardianId,
      subjectId: 'subject-gua1',
    }),
  )
  const input = {
    studentId,
    destination: 'teacher' as const,
    teacherId,
    subject: '  Trip  ',
    body: '  What time? ',
    requestId: 'trip',
  }
  const started = await family.conversationsWorkflow.start(input)
  const thread = { conversationId: started.id }
  const review = (await staff.getConversation(thread)).conversation
    .allowedActions
  const sent = await teacher.conversationsWorkflow.reply({
    ...thread,
    expectedVersion: 1,
    body: 'Meeting at nine',
    requestId: 'time',
  })
  const detail = await family.getConversation({ ...thread, limit: 1 })
  for (const throughSequence of [2, 1])
    await family.conversationsWorkflow.markRead({ ...thread, throughSequence })
  const read = await family.getUnreadConversationCount()
  const unread = await teacher.getUnreadConversationCount()
  await teacher.conversationsWorkflow.markRead({
    ...thread,
    throughSequence: 1,
  })
  await teacher.conversationsWorkflow.startTeacher({
    studentId,
    classGroupId,
    guardianId,
    requestId: 'homework',
    body: 'Bring a book',
    subject: 'Homework',
  })
  const help = await family.conversationsWorkflow.start({
    requestId: 'info',
    destination: 'school',
    subject: 'Office hours',
    body: 'Open on Friday?',
  })
  const office = { conversationId: help.id }
  const filtered = await staff.listConversations({
    destination: 'school',
    order: 'oldest_awaiting',
    search: 'friday',
  })
  await staff.conversationsWorkflow.reply({
    ...office,
    requestId: 'answer',
    expectedVersion: 1,
    body: 'Until noon.',
  })
  const closed = await staff.conversationsWorkflow.resolve({
    ...office,
    requestId: 'close',
    expectedVersion: 2,
  })
  const page = await family.listConversations({ limit: 1, offset: 1 })
  const replay = await family.conversationsWorkflow.start(input)
  return {
    review,
    version: sent.version,
    reply: sent.status,
    more: detail.hasMore,
    author: detail.messages[0].authorName,
    read,
    unread,
    filtered: filtered.items[0].allowedActions,
    closed: closed.status,
    unresolved: await staff.getUnresolvedConversationCount(),
    total: page.total,
    count: page.unreadCount,
    replayVersion: replay.version,
  }
}
