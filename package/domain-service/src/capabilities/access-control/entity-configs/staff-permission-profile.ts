import type { StaffPermissionProfile } from '@edaya/core'
import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { EntityConfigFactory } from '../../../services/entities/entity-config'
import { config } from '../../../services/entities/entity-config'
import { directSchoolTenant } from '../../../services/entities/entity-config/tenant'
import { finishPermissionProfileCatalogDelete, preparePermissionProfileCatalogDelete } from '../delete-permission-profile'

export const staffPermissionProfileConfig: EntityConfigFactory<StaffPermissionProfile> = ({ repositories, atomicExecution }) =>
  config({
    repository: repositories.staffPermissionProfiles,
    tenant: directSchoolTenant(),
    resource: 'staffPermissionProfiles',
    gates: {
      preDelete: (profile, repos: Pick<SchoolRepositories, 'staffManualPermissionAssignments' | 'staffPermissionAssignments' | 'staffPermissionProfileBindings' | 'staffPermissionProfiles'>) => preparePermissionProfileCatalogDelete(profile, repos),
    },
    hooks: {
      postDelete: (profile, repos: Pick<SchoolRepositories, 'academicYears' | 'classGroups' | 'gradeLevels' | 'staffManualPermissionAssignments' | 'staffMembers' | 'staffPermissionAssignments' | 'staffPermissionProfileBindings' | 'staffPermissionProfiles' | 'staffPermissionScopeDefaults' | 'students' | 'subjects'>) => finishPermissionProfileCatalogDelete(profile, repos),
    },
    atomicExecution,
  })
