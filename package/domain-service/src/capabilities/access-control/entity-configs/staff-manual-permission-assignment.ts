import type { StaffManualPermissionAssignment } from '@edaya/core'
import type { EntityConfigFactory } from '../../../services/entities/entity-config'
import { config } from '../../../services/entities/entity-config'
import { directSchoolTenant } from '../../../services/entities/entity-config/tenant'

export const staffManualPermissionAssignmentConfig: EntityConfigFactory<StaffManualPermissionAssignment> = ({ repositories, atomicExecution }) => config({
  repository: repositories.staffManualPermissionAssignments,
  tenant: directSchoolTenant(),
  resource: 'staffManualPermissionAssignments',
  atomicExecution,
})
