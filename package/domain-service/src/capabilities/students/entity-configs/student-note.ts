import type { StudentNote } from '@edaya/core'
import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { EntityConfigFactory } from '../../../services/entities/entity-config'
import { config } from '../../../services/entities/entity-config'
import { directSchoolTenant } from '../../../services/entities/entity-config/tenant'
import { denyResourceAccess } from '../access'

// Extracted from domain/students/student-note.ts (PR3)
export const studentNoteConfig: EntityConfigFactory<StudentNote> = ({ repositories, atomicExecution }) => {
  return {
    ...config({
      repository: repositories.studentNotes,
      tenant: directSchoolTenant(),
      resource: 'studentNotes',

      atomicExecution,
    }),
    gates: {
      preSave: validateStudentNoteSave,
    },
  }
}

export async function validateStudentNoteSave(
  note: StudentNote,
  existing: StudentNote | undefined,
  repositories: Pick<SchoolRepositories, 'students'>,
): Promise<void> {
  const student = await repositories.students.findById(note.studentId)
  if (!student || student.schoolId !== note.schoolId) {
    denyResourceAccess()
  }
  if (existing) {
    if (existing.schoolId !== note.schoolId || existing.studentId !== note.studentId || existing.authorStaffId !== note.authorStaffId) {
      denyResourceAccess()
    }
  }
}
