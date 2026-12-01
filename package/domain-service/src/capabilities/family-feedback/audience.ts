import type {
  AcademicPeriod,
} from '@edaya/core'
import type { FamilyFeedbackContext } from './context'
import type { FamilyFeedbackAudienceWarning, ResolvedAudience } from './types'
import {
  FamilyFeedbackSlot,
  familyFeedbackSlotId,
  FamilyFeedbackSlotStatus,
  FamilyFeedbackTarget,
  familyFeedbackTargetId,
  StudentClassEnrollmentStatus,
  TeacherAssignmentKind,
  TeacherAssignmentStatus,
} from '@edaya/core'
import { formatPersonName } from '../notifications/templates/format-notification-variables'
import { loadInBatches } from '../shared/bounded-reads'
import { loadParticipation } from '../subject-enrollment/participation'

export async function resolveAudience(ctx: FamilyFeedbackContext, campaignId: string, academicYearId: string, period: AcademicPeriod | undefined, classGroupIds: readonly string[], asOf: Date): Promise<ResolvedAudience> {
  const schoolId = ctx.schoolId()
  const [classGroups, classSubjects, assignments, participation] = await Promise.all([
    loadInBatches(classGroupIds, ids => ctx.repositories.classGroups.forSchool!(schoolId).findByIds(ids)),
    loadInBatches(classGroupIds, ids => ctx.repositories.classSubjects.forSchool!(schoolId).list({ classGroupId: { $in: ids } })),
    ctx.repositories.teacherAssignments.forSchool!(schoolId).list({
      academicYearId,
      kind: TeacherAssignmentKind.Subject,
      status: TeacherAssignmentStatus.Active,
    }),
    loadParticipation({
      enrollments: ctx.repositories.enrollments.forSchool!(schoolId),
      subjectEnrollments: ctx.repositories.subjectEnrollments.forSchool!(schoolId),
    }, classGroupIds),
  ])

  const offeredSubjects = classSubjects.filter(cs => cs.isOffered)
  const offeredById = new Map(offeredSubjects.map(cs => [cs.id, cs]))
  const classById = new Map(classGroups.map(cg => [cg.id, cg]))

  const [subjects, teachers] = await Promise.all([
    loadInBatches(offeredSubjects.map(cs => cs.subjectId), ids => ctx.repositories.subjects.forSchool!(schoolId).findByIds(ids)),
    loadInBatches(assignments.map(a => a.teacherId), ids => ctx.repositories.teachers.forSchool!(schoolId).findByIds(ids)),
  ])
  const subjectById = new Map(subjects.map(s => [s.id, s]))
  const activeTeacherById = new Map(teachers.filter(t => t.isActive && t.schoolId === schoolId).map(t => [t.id, t]))

  const assignedClassSubjectIds = new Set<string>()
  const targets: FamilyFeedbackTarget[] = []
  const seenAssignmentIds = new Set<string>()

  for (const assignment of assignments) {
    if (!assignment.classSubjectId || seenAssignmentIds.has(assignment.id))
      continue
    const classSubject = offeredById.get(assignment.classSubjectId)
    if (!classSubject)
      continue
    const teacher = activeTeacherById.get(assignment.teacherId)
    if (!teacher)
      continue
    const classGroup = classById.get(classSubject.classGroupId)
    if (!classGroup)
      continue
    const subject = subjectById.get(classSubject.subjectId)
    seenAssignmentIds.add(assignment.id)
    assignedClassSubjectIds.add(classSubject.id)
    targets.push(new FamilyFeedbackTarget({
      id: familyFeedbackTargetId(campaignId, assignment.id),
      schoolId,
      campaignId,
      classGroupId: classGroup.id,
      classSubjectId: classSubject.id,
      teacherAssignmentId: assignment.id,
      teacherId: teacher.id,
      subjectId: classSubject.subjectId,
      classNameSnapshot: classGroup.name,
      subjectNameSnapshot: subject?.name ?? 'Subject',
      teacherNameSnapshot: formatPersonName(teacher.firstName, teacher.lastName),
    }))
  }

  const warnings: FamilyFeedbackAudienceWarning[] = []
  for (const classSubject of offeredSubjects) {
    if (assignedClassSubjectIds.has(classSubject.id))
      continue
    const classGroup = classById.get(classSubject.classGroupId)
    const subject = subjectById.get(classSubject.subjectId)
    warnings.push({
      code: 'UNASSIGNED_CLASS_SUBJECT',
      classGroupId: classSubject.classGroupId,
      className: classGroup?.name ?? 'Class',
      classSubjectId: classSubject.id,
      subjectName: subject?.name ?? 'Subject',
    })
  }

  // Build subject -> active studentIds respecting student_class_enrollments.status = 'active'
  // AND active student_subject_enrollments for the period or campaign date.
  const activePlacementsByClassSubject = new Map<string, Set<string>>()
  for (const enrollment of participation.enrollments) {
    if (enrollment.deletedAt)
      continue
    const placement = participation.placements.get(enrollment.studentClassEnrollmentId)
    if (!placement || placement.academicYearId !== academicYearId || placement.status !== StudentClassEnrollmentStatus.Active)
      continue
    const activeForSubject = period
      ? enrollment.overlaps(period.startDate, period.endDate)
      : enrollment.effectiveAt(asOf)
    if (!activeForSubject)
      continue
    let studentIds = activePlacementsByClassSubject.get(enrollment.classSubjectId)
    if (!studentIds) {
      studentIds = new Set<string>()
      activePlacementsByClassSubject.set(enrollment.classSubjectId, studentIds)
    }
    studentIds.add(placement.studentId)
  }

  const slots: FamilyFeedbackSlot[] = []
  const eligibleStudents = new Set<string>()
  for (const target of targets) {
    const studentIds = activePlacementsByClassSubject.get(target.classSubjectId)
    if (!studentIds?.size)
      continue
    for (const studentId of [...studentIds].sort()) {
      eligibleStudents.add(studentId)
      slots.push(new FamilyFeedbackSlot({
        id: familyFeedbackSlotId(campaignId, target.id, studentId),
        schoolId,
        campaignId,
        targetId: target.id,
        studentId,
        status: FamilyFeedbackSlotStatus.Open,
      }))
    }
  }

  return {
    targets,
    slots,
    eligibleStudentCount: eligibleStudents.size,
    warnings,
  }
}
