import type { StaffAssignment } from '@edaya/core'
import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { EntityConfigFactory, EntityTenantResolver } from '../../../services/entities/entity-config'
import type { AccessRepositories } from '../../shared/repositories'
import { config } from '../../../services/entities/entity-config'
import { indirectTenant, resolveClassSubjectSchoolId, resolveLessonSessionSchoolId } from '../../../services/entities/entity-config/tenant'
import { denyResourceAccess, resolveStaffAssignmentTarget, validateStaffAssignmentPermissionSelection } from '../access'

// Extracted from domain/school/staff-assignment.ts (PR3)
export const staffAssignmentConfig: EntityConfigFactory<StaffAssignment> = ({ repositories, atomicExecution }) =>
  config({
    repository: repositories.staffAssignments,
    tenant: staffAssignmentTenant(),
    resource: 'staffAssignments',

    gates: {
      preSave: validateStaffAssignmentSave,
    },

    atomicExecution,
  })

function staffAssignmentTenant(): EntityTenantResolver<StaffAssignment> {
  return indirectTenant(async (entity, repositories: Pick<SchoolRepositories, 'assessments' | 'classGroups' | 'classSubjects' | 'lessonSessions'>) => {
    if (entity.classGroupId)
      return (await repositories.classGroups.findById(entity.classGroupId))?.schoolId
    if (entity.classSubjectId)
      return resolveClassSubjectSchoolId(repositories, entity.classSubjectId)
    if (entity.lessonSessionId)
      return resolveLessonSessionSchoolId(repositories, entity.lessonSessionId)
    if (entity.assessmentId) {
      const assessment = await repositories.assessments.findById(entity.assessmentId)
      if (!assessment) {
        return undefined
      }
      return (await repositories.classGroups.findById(assessment.classGroupId))?.schoolId
    }
    return undefined
  })
}

export async function validateStaffAssignmentSave(
  assignment: StaffAssignment,
  _existing: StaffAssignment | undefined,
  repositories: AccessRepositories,
): Promise<void> {
  const staffMember = await repositories.staffMembers.findById(assignment.staffId)
  if (!staffMember) {
    denyResourceAccess()
  }
  const targetSchoolId = await resolveStaffAssignmentTargetSchoolId(assignment, repositories)
  if (!targetSchoolId || staffMember.schoolId !== targetSchoolId) {
    denyResourceAccess()
  }

  const academicYear = await repositories.academicYears.findById(assignment.academicYearId)
  if (!academicYear || academicYear.schoolId !== staffMember.schoolId) {
    denyResourceAccess()
  }

  if ((assignment.permissions?.length ?? 0) > 0) {
    const target = await resolveStaffAssignmentTarget(assignment, repositories)
    validateStaffAssignmentPermissionSelection(assignment, target)
  }
}

async function resolveStaffAssignmentTargetSchoolId(
  assignment: StaffAssignment,
  repositories: Pick<SchoolRepositories, 'assessments' | 'classGroups' | 'classSubjects' | 'lessonSessions'>,
): Promise<string | undefined> {
  if (assignment.classGroupId) {
    return (await repositories.classGroups.findById(assignment.classGroupId))?.schoolId
  }
  if (assignment.classSubjectId) {
    const classSubject = await repositories.classSubjects.findById(assignment.classSubjectId)
    if (!classSubject)
      return undefined
    return (await repositories.classGroups.findById(classSubject.classGroupId))?.schoolId
  }
  if (assignment.lessonSessionId) {
    return resolveLessonSessionSchoolId(repositories, assignment.lessonSessionId)
  }
  if (assignment.assessmentId) {
    const assessment = await repositories.assessments.findById(assignment.assessmentId)
    if (!assessment) {
      return undefined
    }
    return (await repositories.classGroups.findById(assessment.classGroupId))?.schoolId
  }
  return undefined
}
