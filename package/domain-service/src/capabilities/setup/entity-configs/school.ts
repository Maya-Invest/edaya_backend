import type { BaseRepositoryInterface, Filter, School } from '@edaya/core'
import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { EntityConfigFactory, EntityConfigFactoryInput, EntityTenantResolver, EntityWithId, ManagedEntityServiceConfig } from '../../../services/entities/entity-config'
import { BusinessRuleViolationError } from '@edaya/core'

import { config } from '../../../services/entities/entity-config'

import { resolveIdFromFilter } from '../../../services/entities/entity-config/tenant'
import { repositoriesOf } from '../../shared/repositories'
import { validateSchoolOwnership } from './validate-school-ownership'

// Extracted from domain/school/school.ts (PR3)
export const schoolConfig: EntityConfigFactory<School> = (input) => {
  const inputRepositories = repositoriesOf(input, ['schools'])
  return ({
    ...schoolEntityConfig(input, inputRepositories.schools),
    writeLockGroup: '0-finance-state',
    gates: { preSave: async (school, existing, repositories: Pick<SchoolRepositories, 'catalogServices' | 'payments' | 'studentCharges' | 'studentYearAccounts'>) => {
      validateSchoolOwnership(school, existing)
      if (existing && existing.financeCurrency !== school.financeCurrency) {
        const counts = await Promise.all([
          repositories.catalogServices.count({ schoolId: school.id }),
          repositories.studentYearAccounts.count({ schoolId: school.id }),
          repositories.studentCharges.count({ schoolId: school.id }),
          repositories.payments.count({ schoolId: school.id }),
        ])
        if (counts.some(count => count > 0))
          throw new BusinessRuleViolationError('SCHOOL_CURRENCY_LOCKED', 'School currency cannot change after financial records exist')
      }
    } },
  })
}

export function schoolEntityTenant<T extends EntityWithId>(): EntityTenantResolver<T> {
  return {
    resolve: entity => entity.id,
    resolveFromFilter: resolveIdFromFilter,
    scopeFilter: schoolId => ({ id: schoolId } as Filter<T>),
  }
}

export function schoolEntityConfig<T extends EntityWithId>(
  input: EntityConfigFactoryInput,
  repository: BaseRepositoryInterface<T>,
): ManagedEntityServiceConfig<T> {
  const { atomicExecution } = input

  return config({
    repository,
    tenant: schoolEntityTenant<T>(),
    resource: 'schools',
    atomicExecution,
  })
}
