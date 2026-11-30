import type { SubjectCategoryEntity } from '@edaya/core'
import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { EntityConfigFactory } from '../../../services/entities/entity-config'
import { BusinessRuleViolationError } from '@edaya/core'
import { config } from '../../../services/entities/entity-config'
import { directSchoolTenant } from '../../../services/entities/entity-config/tenant'
import { requireSchool } from '../../../services/require-school'

export const subjectCategoryConfig: EntityConfigFactory<SubjectCategoryEntity> = ({ repositories, atomicExecution }) =>
  config({
    repository: repositories.subjectCategories,
    tenant: directSchoolTenant(),
    resource: 'subjectCategories',
    gates: {
      preSave: validateSubjectCategorySave,
      preDelete: validateSubjectCategoryDelete,
    },
    atomicExecution,
  })

async function validateSubjectCategorySave(
  category: SubjectCategoryEntity,
  _existing: SubjectCategoryEntity | undefined,
  repositories: Pick<SchoolRepositories, 'schools'>,
): Promise<void> {
  await requireSchool(repositories.schools, category.schoolId)
}

async function validateSubjectCategoryDelete(
  category: SubjectCategoryEntity,
  repositories: Pick<SchoolRepositories, 'subjects'>,
): Promise<void> {
  const subject = await repositories.subjects.findOne({ categoryId: category.id })
  if (subject) {
    throw new BusinessRuleViolationError(
      'SUBJECT_CATEGORY_IN_USE',
      `Subject category ${category.name} is still used by a subject`,
    )
  }
}
