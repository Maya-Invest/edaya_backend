import type { StaffPermissionProfile } from '@edaya/core'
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
      preDelete: (profile, repos) => preparePermissionProfileCatalogDelete(profile, repos),
    },
    hooks: {
      postDelete: (profile, repos) => finishPermissionProfileCatalogDelete(profile, repos),
    },
    atomicExecution,
  })
