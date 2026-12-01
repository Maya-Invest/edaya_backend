import type { Guardian } from '@edaya/core'
import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { EntityConfigFactory } from '../../../services/entities/entity-config'

import { AttachmentOwnerKind, BusinessRuleViolationError } from '@edaya/core'
import { config } from '../../../services/entities/entity-config'
import { directSchoolTenant } from '../../../services/entities/entity-config/tenant'
import { assertUniqueHumanIdentifier } from '../../shared/human-identifier-uniqueness'

// Extracted from domain/students/guardian.ts (PR3)
export const guardianConfig: EntityConfigFactory<Guardian> = ({ repositories, atomicExecution }) => {
  return {
    ...config({
      repository: repositories.guardians,
      tenant: directSchoolTenant(),
      resource: 'guardians',

      atomicExecution,
    }),
    gates: {
      preSave: validateGuardianSave,
      preDelete: validateGuardianDelete,
    },
  }
}

async function validateGuardianSave(
  guardian: Guardian,
  _existing: Guardian | undefined,
  repositories: Pick<SchoolRepositories, 'guardians'>,
): Promise<void> {
  await assertUniqueHumanIdentifier({
    identifier: guardian.identifier,
    schoolId: guardian.schoolId,
    entityId: guardian.id,
    errorCode: 'IDENTIFIER_UNAVAILABLE',
    entityLabel: 'Guardian',
    findCandidates: identifier => repositories.guardians.list({ schoolId: guardian.schoolId, identifier: { $normalizedCandidate: identifier } }),
  })
}

async function validateGuardianDelete(
  guardian: Guardian,
  repositories: Pick<SchoolRepositories, 'attachments' | 'guardianLinks'>,
): Promise<void> {
  const [links, attachments] = await Promise.all([
    repositories.guardianLinks.list({ guardianId: guardian.id }),
    repositories.attachments.list({ ownerKind: AttachmentOwnerKind.Guardian, ownerId: guardian.id }),
  ])
  if (links.length > 0 || attachments.length > 0) {
    throw new BusinessRuleViolationError('GUARDIAN_HAS_DEPENDENCIES', `Cannot delete guardian ${guardian.id}: dependent records still exist`)
  }
}
