import type { AcademicYear } from '@edaya/core'
import type { EntityConfigFactory } from '../../../services/entities/entity-config'
import type { SubjectParticipationRepositories } from '../../subject-enrollment/repositories'

import { config } from '../../../services/entities/entity-config'
import { directSchoolTenant } from '../../../services/entities/entity-config/tenant'
import { reconcileYearSelections } from '../../subject-enrollment/calendar'
import { validateAcademicYearDelete } from './academic-calendar-dependencies'
import { validateAcademicYearSave } from './validate-academic-year-save'

// Extracted from domain/school/academic-year.ts (PR3)
export const academicYearConfig: EntityConfigFactory<AcademicYear> = ({ repositories, atomicExecution }) =>
  config({
    repository: repositories.academicYears,
    tenant: directSchoolTenant(),
    resource: 'academicYears',
    writeLockGroup: 'academic-state',
    hooks: { postSave: (year, previous, repositories: SubjectParticipationRepositories) => reconcileYearSelections(repositories, year, previous) },

    gates: {
      preSave: validateAcademicYearSave,
      preDelete: validateAcademicYearDelete,
    },
    atomicExecution,
  })
