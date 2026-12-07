import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { EntityConfigFactory } from '../../../services/entities/entity-config'
import { BusinessRuleViolationError, GradeLevel, withShortName } from '@edaya/core'

import { normalizeCommandRequest } from '../../../services/commands/command-execution'
import { config } from '../../../services/entities/entity-config'
import { directSchoolTenant } from '../../../services/entities/entity-config/tenant'

// Extracted from domain/school/grade-level.ts (PR3)
export const gradeLevelConfig: EntityConfigFactory<GradeLevel> = ({ repositories, atomicExecution, durableWork }) =>
  config({
    repository: repositories.gradeLevels,
    tenant: directSchoolTenant(),
    resource: 'gradeLevels',
    projectRead: async (level) => {
      if (!durableWork)
        return level
      const gradingPolicies = await Promise.all(level.gradingPolicies.map(async (policy) => {
        if (policy.status !== 'updating' || !policy.workId)
          return policy
        const state = await durableWork.getState(policy.workId)
        return !state || state.status === 'dead' || state.status === 'failed' ? { ...policy, status: 'failed' as const, failureCode: 'GRADING_UPDATE_FAILED' } : policy
      }))
      return new GradeLevel(withShortName({ ...level.data, gradingPolicies }))
    },
    writeLockGroup: 'academic-state',
    gates: { preSave: async (level, existing) => {
      if (normalizeCommandRequest(level.reportSettings) !== normalizeCommandRequest(existing?.reportSettings ?? []))
        throw new BusinessRuleViolationError('REPORT_CONFIGURATION_COMMAND_REQUIRED', 'Use the report configuration command')
      if (normalizeCommandRequest(level.gradingPolicies) !== normalizeCommandRequest(existing?.gradingPolicies ?? []))
        throw new BusinessRuleViolationError('GRADING_COMMAND_REQUIRED', 'Use the grading configuration command')
    }, preDelete: async (level, repos: Pick<SchoolRepositories, 'catalogServices' | 'reportModules' | 'subjects'>) => {
      if (await repos.reportModules.count({ gradeLevelId: level.id }) || await repos.subjects.count({ gradeLevelId: level.id }) || (await repos.catalogServices.list({ schoolId: level.schoolId })).some(fee => fee.autoBilling.mode === 'matching' && fee.autoBilling.gradeLevelIds?.includes(level.id)))
        throw new BusinessRuleViolationError('GRADE_LEVEL_HAS_SUBJECTS', 'Remove subjects before deleting their grade level')
    } },

    atomicExecution,
  })
