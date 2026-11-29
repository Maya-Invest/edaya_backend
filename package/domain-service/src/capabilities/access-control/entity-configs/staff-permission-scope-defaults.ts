import type { StaffPermissionScopeDefaults } from '@edaya/core'
import type { EntityConfigFactory } from '../../../services/entities/entity-config'
import { config } from '../../../services/entities/entity-config'
import { directSchoolTenant } from '../../../services/entities/entity-config/tenant'

export const staffPermissionScopeDefaultsConfig: EntityConfigFactory<StaffPermissionScopeDefaults> = ({ repositories, atomicExecution }) => config({
  repository: repositories.staffPermissionScopeDefaults,
  tenant: directSchoolTenant(),
  resource: 'staffPermissionScopeDefaults',
  atomicExecution,
})
