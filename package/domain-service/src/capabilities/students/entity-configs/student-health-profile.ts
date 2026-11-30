import type { StudentHealthProfile } from '@edaya/core'
import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { EntityConfigFactory } from '../../../services/entities/entity-config'
import { BusinessRuleViolationError } from '@edaya/core'
import { config } from '../../../services/entities/entity-config'
import { directSchoolTenant } from '../../../services/entities/entity-config/tenant'
import { denyResourceAccess } from '../access'

// Extracted from domain/students/student-health-profile.ts (PR3)
export const studentHealthProfileConfig: EntityConfigFactory<StudentHealthProfile> = ({ repositories, atomicExecution }) => {
  return {
    ...config({
      repository: repositories.studentHealthProfiles,
      tenant: directSchoolTenant(),
      resource: 'studentHealthProfiles',

      atomicExecution,
    }),
    gates: {
      preSave: validateStudentHealthProfileSave,
    },
  }
}

async function validateStudentHealthProfileSave(
  profile: StudentHealthProfile,
  existing: StudentHealthProfile | undefined,
  repositories: Pick<SchoolRepositories, 'studentHealthProfiles' | 'students'>,
): Promise<void> {
  const student = await repositories.students.findById(profile.studentId)
  if (!student || student.schoolId !== profile.schoolId) {
    denyResourceAccess()
  }
  if (existing && (existing.schoolId !== profile.schoolId || existing.studentId !== profile.studentId)) {
    denyResourceAccess()
  }
  const profiles = await repositories.studentHealthProfiles.list({
    schoolId: profile.schoolId,
    studentId: profile.studentId,
  })
  const duplicate = profiles.find(item => item.id !== profile.id)
  if (duplicate) {
    throw new BusinessRuleViolationError('STUDENT_HEALTH_PROFILE_ALREADY_EXISTS', `Student ${profile.studentId} already has a health profile`)
  }
}
