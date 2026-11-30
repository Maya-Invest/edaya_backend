import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { describe, expect, test } from 'bun:test'

const sourceRoot = join(import.meta.dir, '../../../src')
const configRoot = join(sourceRoot, 'services/entities/config')
const capabilitiesRoot = join(sourceRoot, 'capabilities')

const indirectParentGateExceptions = new Set<string>([])

const directDeleteGateExceptions = new Set([
  'capabilities/invitations/entity-configs/account-invitation.ts',
  'capabilities/communications/entity-configs/message-delivery.ts',
  'capabilities/notifications/entity-configs/school-notification-templates.ts',
  'capabilities/scheduling/entity-configs/calendar-event.ts',
  'capabilities/scheduling/entity-configs/period-definition.ts',
  'capabilities/files/entity-configs/attachment.ts',
  'capabilities/setup/entity-configs/school.ts',
  'capabilities/behavior/entity-configs/disciplinary-action.ts',
  'capabilities/students/entity-configs/guardian-student-link.ts',
  'capabilities/students/entity-configs/student-health-profile.ts',
  'capabilities/students/entity-configs/student-note.ts',
  'capabilities/files/entity-configs/student-photo-submission.ts',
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

/** Every `capabilities/<area>/entity-configs/` folder, with paths relative to `src/`. */
function listConfigSources(): ConfigSource[] {
  return readdirSync(capabilitiesRoot, { withFileTypes: true })
    .filter(entry => entry.isDirectory() && existsSync(join(capabilitiesRoot, entry.name, 'entity-configs')))
    .flatMap(entry => readConfigTree(join(capabilitiesRoot, entry.name, 'entity-configs'), sourceRoot))
}

describe('entity config linter', () => {
  test('keeps only the registry in services/entities/config; configs live with their capability', () => {
    expect(readdirSync(configRoot)).toEqual(['index.ts'])
  })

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
