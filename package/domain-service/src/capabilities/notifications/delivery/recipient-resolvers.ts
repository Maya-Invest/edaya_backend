import type { CalendarEvent, Guardian, GuardianStudentLink, NotificationRecipient } from '@edaya/core'
import type { SchoolRepositories } from '../../../ports/school-repositories'
import {
  CalendarEventScopeKind,
  MessageDeliveryRecipientKind,
  StudentClassEnrollmentStatus,
} from '@edaya/core'
import { loadInBatches } from '../../shared/bounded-reads'
import { uniqueNotificationRecipients } from './recipient-utils'

async function resolveStudentRecipients(
  repositories: Pick<SchoolRepositories, 'students'>,
  schoolId: string,
  studentIds: readonly string[],
): Promise<NotificationRecipient[]> {
  const recipients: NotificationRecipient[] = []
  const students = new Map((await loadInBatches([...new Set(studentIds)], ids => repositories.students.findByIds(ids))).map(student => [student.id, student]))
  for (const studentId of studentIds) {
    const student = students.get(studentId)
    if (!student || student.schoolId !== schoolId || !student.subjectId) {
      continue
    }
    recipients.push({
      kind: MessageDeliveryRecipientKind.Student,
      id: student.id,
      subjectId: student.subjectId,
    })
  }
  return recipients
}

export async function resolveGuardiansForStudents(
  repositories: Pick<SchoolRepositories, 'guardianLinks' | 'guardians'>,
  schoolId: string,
  studentIds: readonly string[],
  linkFilter: (link: GuardianStudentLink) => boolean,
  guardianFilter: (guardian: Guardian) => boolean,
): Promise<NotificationRecipient[]> {
  const recipients: NotificationRecipient[] = []
  const links = await loadInBatches(studentIds, ids => repositories.guardianLinks.list({ schoolId, studentId: { $in: ids } }))
  // Apply each child's permissions before deduplicating shared guardians.
  const ids = links.filter(link => link.schoolId === schoolId && linkFilter(link)).map(link => link.guardianId)
  const guardians = await loadInBatches(ids, chunk => repositories.guardians.list({ schoolId, id: { $in: chunk } }))
  for (const guardian of guardians) {
    if (guardian.schoolId !== schoolId || !guardianFilter(guardian) || !guardian.subjectId)
      continue
    recipients.push({ kind: MessageDeliveryRecipientKind.Guardian, id: guardian.id, subjectId: guardian.subjectId })
  }

  return recipients
}

export async function resolveClassGroupStudentAndGuardianRecipients(
  repositories: Pick<SchoolRepositories, 'enrollments' | 'guardianLinks' | 'guardians' | 'students'>,
  schoolId: string,
  classGroupId: string,
  linkFilter: (link: GuardianStudentLink) => boolean = () => true,
): Promise<NotificationRecipient[]> {
  const enrollments = await repositories.enrollments.list({
    classGroupId,
    status: StudentClassEnrollmentStatus.Active,
  })
  if (enrollments.length === 0) {
    return []
  }

  const studentRecipients = await resolveStudentRecipients(
    repositories,
    schoolId,
    enrollments.map(enrollment => enrollment.studentId),
  )
  const guardianRecipients = await resolveGuardiansForStudents(
    repositories,
    schoolId,
    enrollments.map(enrollment => enrollment.studentId),
    linkFilter,
    guardian => guardian.hasAccess,
  )

  return uniqueNotificationRecipients([...studentRecipients, ...guardianRecipients])
}

export async function resolveStudentAndAcademicGuardianRecipients(
  repositories: Pick<SchoolRepositories, 'guardianLinks' | 'guardians' | 'students'>,
  schoolId: string,
  studentId: string,
): Promise<NotificationRecipient[]> {
  const studentRecipients = await resolveStudentRecipients(repositories, schoolId, [studentId])
  const guardianRecipients = await resolveGuardiansForStudents(
    repositories,
    schoolId,
    [studentId],
    link => link.receivesAcademicReports,
    () => true,
  )

  return uniqueNotificationRecipients([...studentRecipients, ...guardianRecipients])
}

export async function resolveCalendarEventRecipients(
  repositories: Pick<SchoolRepositories, 'classGroups' | 'enrollments' | 'guardianLinks' | 'guardians' | 'students'>,
  event: CalendarEvent,
): Promise<NotificationRecipient[]> {
  if (event.scopeKind === CalendarEventScopeKind.School) {
    return []
  }

  if (event.scopeKind === CalendarEventScopeKind.ClassGroup && event.scopeId) {
    const classGroup = await repositories.classGroups.findById(event.scopeId)
    if (!classGroup || classGroup.schoolId !== event.schoolId) {
      return []
    }
    return resolveClassGroupStudentAndGuardianRecipients(
      repositories,
      event.schoolId,
      classGroup.id,
      () => true,
    )
  }

  if (event.scopeKind === CalendarEventScopeKind.GradeLevel && event.scopeId) {
    const classGroups = await repositories.classGroups.list()
    const scopedClassGroups = classGroups.filter(classGroup =>
      classGroup.schoolId === event.schoolId
      && classGroup.academicYearId === event.academicYearId
      && classGroup.gradeLevelId === event.scopeId,
    )
    const recipients: NotificationRecipient[] = []
    for (const classGroup of scopedClassGroups) {
      recipients.push(...await resolveClassGroupStudentAndGuardianRecipients(
        repositories,
        event.schoolId,
        classGroup.id,
        () => true,
      ))
    }
    return uniqueNotificationRecipients(recipients)
  }

  return []
}
