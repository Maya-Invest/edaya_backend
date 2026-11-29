import type { StaffPermissionProfileBinding } from '@edaya/core'
import type { EntityConfigFactory } from '../../../services/entities/entity-config'
import { config } from '../../../services/entities/entity-config'
import { directSchoolTenant } from '../../../services/entities/entity-config/tenant'

export const staffPermissionProfileBindingConfig: EntityConfigFactory<StaffPermissionProfileBinding> = ({ repositories, atomicExecution }) =>
  config({
    repository: repositories.staffPermissionProfileBindings,
    tenant: directSchoolTenant(),
    resource: 'staffPermissionProfileBindings',
    atomicExecution,
  })
