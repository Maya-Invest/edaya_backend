import type { SubjectMatter } from '@edaya/core'

import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { EntityConfigFactory, EntityTenantResolver } from '../../../services/entities/entity-config'

import { BusinessRuleViolationError } from '@edaya/core'
import { config } from '../../../services/entities/entity-config'
import { indirectTenant } from '../../../services/entities/entity-config/tenant'
import { validateClassSubjectMatterDelete } from './class-subject-matter'

// Extracted from domain/academics/subject-matter.ts (PR3)
export const subjectMatterConfig: EntityConfigFactory<SubjectMatter> = ({ repositories, atomicExecution }) =>
  config({
    repository: repositories.subjectMatters,
    tenant: subjectMatterTenant(),
    resource: 'subjectMatters',
    writeLockGroup: 'academic-state',
    gates: { preSave: validateSubjectMatterSave, preDelete: removeUnusedMatterLinks },

    atomicExecution,
  })

function subjectMatterTenant(): EntityTenantResolver<SubjectMatter> {
  return indirectTenant(async (entity, repositories: Pick<SchoolRepositories, 'subjects'>) => {
    const subject = await repositories.subjects.findById(entity.subjectId)
    return subject?.schoolId
  })
}

/** Delete mirrors before their anchor, in the already authorized parent transaction. */
async function removeUnusedMatterLinks(matter: SubjectMatter, repositories: Pick<SchoolRepositories, 'classSubjectMatters' | 'classSubjectProgress'>): Promise<void> {
  const classMatters = await repositories.classSubjectMatters.list({ subjectMatterId: matter.id })
  for (const mirrored of classMatters)
    await validateClassSubjectMatterDelete(mirrored, repositories)
  await repositories.classSubjectMatters.batchDelete(classMatters.map(entry => entry.id))
}

export async function validateSubjectMatterSave(matter: SubjectMatter, existing: SubjectMatter | undefined, repositories: Pick<SchoolRepositories, 'subjects'>): Promise<void> {
  if (existing && existing.subjectId !== matter.subjectId)
    throw new BusinessRuleViolationError('SUBJECT_MATTER_IDENTITY_IMMUTABLE', 'A chapter cannot move to another subject')
  if (!await repositories.subjects.findById(matter.subjectId))
    throw new BusinessRuleViolationError('UNKNOWN_SUBJECT', 'Chapter subject does not exist')
}
