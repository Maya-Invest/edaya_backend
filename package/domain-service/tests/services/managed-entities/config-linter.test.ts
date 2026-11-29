import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { describe, expect, test } from 'bun:test'

const sourceRoot = join(import.meta.dir, '../../../src')
const configRoot = join(sourceRoot, 'services/entities/config')
const capabilitiesRoot = join(sourceRoot, 'capabilities')

const indirectParentGateExceptions = new Set([
  'scheduling/attendance.ts',
])

const directDeleteGateExceptions = new Set([
  'access/account-invitation.ts',
  'messaging/message-delivery.ts',
  'messaging/school-notification-templates.ts',
  'scheduling/calendar-event.ts',
  'scheduling/period-definition.ts',
  'school/attachment.ts',
  'school/school.ts',
  'students/disciplinary-action.ts',
  'students/guardian-student-link.ts',
  'students/student-health-profile.ts',
  'students/student-note.ts',
  'students/student-photo-submission.ts',
  'capabilities/access-control/entity-configs/staff-manual-permission-assignment.ts',
  'capabilities/access-control/entity-configs/staff-permission-profile-binding.ts',
  'capabilities/access-control/entity-configs/staff-permission-scope-defaults.ts',
])

interface ConfigSource {
  path: string
  source: string
}

function readConfigTree(directory: string, base: string, prefix = ''): ConfigSource[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const entryPath = join(directory, entry.name)
    if (entry.isDirectory())
      return readConfigTree(entryPath, base, prefix)
    if (!entry.name.endsWith('.ts'))
      return []

    return [{
      path: `${prefix}${relative(base, entryPath).replaceAll('\\', '/')}`,
      source: readFileSync(entryPath, 'utf8'),
    }]
  })
}

/** Legacy configs (paths relative to the config root) plus every `capabilities/<area>/entity-configs/` folder. */
function listConfigSources(): ConfigSource[] {
  const capabilityConfigs = readdirSync(capabilitiesRoot, { withFileTypes: true })
    .filter(entry => entry.isDirectory() && existsSync(join(capabilitiesRoot, entry.name, 'entity-configs')))
    .flatMap(entry => readConfigTree(join(capabilitiesRoot, entry.name, 'entity-configs'), sourceRoot))
  return [...readConfigTree(configRoot, configRoot), ...capabilityConfigs]
}

describe('entity config linter', () => {
  test('rejects authorization bypasses in entity configs', () => {
    const noopConfigs = listConfigSources()
      .filter(config => /noop(?:Save|Delete)Access/.test(config.source))
      .map(config => config.path)
      .sort()

    expect(noopConfigs).toEqual([])
  })

  test('requires indirect tenant configs to declare parent save gates or explicit exceptions', () => {
    const missingParentGates = listConfigSources()
      .filter(config => /indirectTenant|LinkedTenant|Tenant\(/.test(config.source))
      .filter(config => !/directSchoolTenant|schoolEntityTenant/.test(config.source))
      .filter(config => !/preSave\s*:/.test(config.source))
      .map(config => config.path)
      .sort()

    expect(missingParentGates).toEqual([...indirectParentGateExceptions].sort())
  })

  test('requires direct school tenant configs to declare delete gates or explicit exceptions', () => {
    const missingDeleteGates = listConfigSources()
      .filter(config => /directSchoolTenant|schoolEntityTenant/.test(config.source))
      .filter(config => !/preDelete\s*:/.test(config.source))
      .map(config => config.path)
      .sort()

    expect(missingDeleteGates).toEqual([...directDeleteGateExceptions].sort())
  })
})
