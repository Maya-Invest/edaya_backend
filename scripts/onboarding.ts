// Rebuild pinned bootstrap data from the matching backend checkout.
import {
  listOnboardingDatasets,
  listStructureTemplatesForCountry,
  resolveOnboardingDataset,
} from '../../edaya_backend/tooling/fixtures/src/onboarding/registry'
import { ACCESS_ROLE_ID_BY_INVITE_ROLE } from '../../edaya_backend/package/domain-service/src/capabilities/onboarding/staff-invite-roles'
import { getStaffInvitePermissionPreset } from '../../edaya_backend/package/domain-service/src/capabilities/onboarding/default-access-roles'
import {
  presetScopeSelections,
  corePermissionDefinition,
} from '../../edaya_backend/package/domain-core/src/index'
const choices = listOnboardingDatasets()
const dataset = resolveOnboardingDataset(choices[0].id, choices[0].version)
const templates = listStructureTemplatesForCountry('CI').templates.map(
  ({ subjectCategories, ...t }) => ({
    ...t,
    subjects: t.subjects.map(({ categoryCode, ...s }) => s),
  }),
)
const roles = Object.fromEntries(
  Object.entries(ACCESS_ROLE_ID_BY_INVITE_ROLE).map(([k, v]) => {
    const preset = getStaffInvitePermissionPreset(v)!
    const selections = presetScopeSelections(preset.permissions)
    const grants = preset.permissions.map((permission) => {
      const rule = corePermissionDefinition(permission)
      const policy = rule.scopePolicy
      if (
        !rule.staffAssignable ||
        (policy.mode !== 'none' && policy.mode !== 'resources')
      )
        throw Error(permission)
      const scopes =
        policy.mode === 'none'
          ? [{ kind: 'school' }]
          : selections.filter((scope) =>
              policy.allowedKinds.includes(scope.grain),
            )
      if (!scopes.length) throw Error(permission)
      return { permission, source: 'manual', scopes }
    })
    return [k, { ...preset, grants }]
  }),
)
export const published = { choices, dataset, templates, roles }
if (import.meta.main)
  await Bun.write(
    'compatibility/onboarding.json',
    JSON.stringify(published) + '\n',
  )
