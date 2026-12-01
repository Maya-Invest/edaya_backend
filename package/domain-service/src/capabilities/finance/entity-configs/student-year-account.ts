import type { StudentYearAccount } from '@edaya/core'
import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { EntityConfigFactory, EntityTenantResolver } from '../../../services/entities/entity-config'
import { BusinessRuleViolationError } from '@edaya/core'
import { config } from '../../../services/entities/entity-config'
import { indirectTenant } from '../../../services/entities/entity-config/tenant'
import { assertSchoolCurrency } from '../school-currency'

export const studentYearAccountConfig: EntityConfigFactory<StudentYearAccount> = ({ repositories, atomicExecution }) =>
  config({
    repository: repositories.studentYearAccounts,
    tenant: accountTenant(),
    resource: 'studentYearAccounts',
    gates: {
      preSave: validateStudentYearAccountSave,
      preDelete: validateStudentYearAccountDelete,
    },
    atomicExecution,
  })

function accountTenant(): EntityTenantResolver<StudentYearAccount> {
  return indirectTenant(async entity => entity.schoolId)
}

export async function validateStudentYearAccountSave(
  entity: StudentYearAccount,
  existing: StudentYearAccount | undefined,
  repositories: Pick<SchoolRepositories, 'schools'>,
): Promise<void> {
  await assertSchoolCurrency(repositories, entity.schoolId, entity.currency)
  if (entity.availableBalance.amount < 0) {
    throw new BusinessRuleViolationError('NEGATIVE_AVAILABLE_FUNDS', `Account ${entity.id} available funds cannot be negative`)
  }
  if (!existing)
    return
  if (existing.schoolId !== entity.schoolId || existing.studentId !== entity.studentId
    || existing.academicYearId !== entity.academicYearId || existing.currency !== entity.currency) {
    throw new BusinessRuleViolationError('ACCOUNT_IDENTITY_LOCKED', `Account ${existing.id} identity cannot change`)
  }
}

async function validateStudentYearAccountDelete(): Promise<void> {
  throw new BusinessRuleViolationError('ACCOUNT_DELETE_BLOCKED', 'Student year accounts cannot be deleted')
}
