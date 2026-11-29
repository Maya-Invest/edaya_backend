import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { afterEach, describe, expect, test } from 'bun:test'
import { findDependencyGraphViolations } from '../lib/dependency-graph.ts'

describe('findDependencyGraphViolations', () => {
  const temporaryDirectories: string[] = []

  afterEach(() => {
    for (const directory of temporaryDirectories.splice(0))
      rmSync(directory, { recursive: true, force: true })
  })

  function createRepoRoot(): string {
    const root = mkdtempSync(join(tmpdir(), 'edaya-dependency-graph-test-'))
    temporaryDirectories.push(root)
    return root
  }

  function write(root: string, relativePath: string, contents: string): void {
    const filePath = join(root, relativePath)
    mkdirSync(dirname(filePath), { recursive: true })
    writeFileSync(filePath, contents)
  }

  function manifest(root: string, directory: string, name: string, dependencies: string[] = [], devDependencies: string[] = []): void {
    const record = (names: string[]) => Object.fromEntries(names.map(dependency => [dependency, 'workspace:*']))
    write(root, `${directory}/package.json`, JSON.stringify({ name, dependencies: record(dependencies), devDependencies: record(devDependencies) }))
  }

  function baseline(root: string): void {
    manifest(root, 'package/notification-templates', '@edaya/notification-templates')
    manifest(root, 'package/domain-core', '@edaya/core', ['@edaya/notification-templates'])
    manifest(root, 'package/domain-authorization', '@edaya/authorization', ['@edaya/core'])
    manifest(root, 'package/domain-service', '@edaya/service', ['@edaya/authorization', '@edaya/core'])
    manifest(root, 'package/adaptor-postgres', '@edaya/adaptor-postgres', ['@edaya/core', '@edaya/service'], ['@edaya/authorization'])
    manifest(root, 'apps/api', '@edaya/api', ['@edaya/service'], ['@edaya/fixtures'])
    manifest(root, 'tooling/fixtures', '@edaya/fixtures', ['@edaya/core'])
  }

  test('the current repository satisfies the graph rules', () => {
    expect(findDependencyGraphViolations(resolve(import.meta.dirname, '../../..'))).toEqual([])
  })

  test('accepts the allowed layering', () => {
    const root = createRepoRoot()
    baseline(root)
    write(root, 'package/domain-service/src/index.ts', 'import type { Student } from \'@edaya/core\'\nimport {\n  check,\n} from \'@edaya/authorization\'\n')
    expect(findDependencyGraphViolations(root)).toEqual([])
  })

  test('rejects edges that invert the domain direction', () => {
    const root = createRepoRoot()
    baseline(root)
    manifest(root, 'package/domain-core', '@edaya/core', ['@edaya/notification-templates', '@edaya/service'])
    expect(findDependencyGraphViolations(root)).toContainEqual({ label: 'disallowed workspace dependency', message: '@edaya/core -> @edaya/service' })
  })

  test('rejects libraries that depend on apps or tooling, even as dev dependencies', () => {
    const root = createRepoRoot()
    baseline(root)
    manifest(root, 'package/domain-authorization', '@edaya/authorization', ['@edaya/core'], ['@edaya/fixtures'])
    expect(findDependencyGraphViolations(root).map(violation => violation.label)).toContain('library depends on app or tooling')
  })

  test('rejects undeclared internal imports, including multi-line and dynamic imports', () => {
    const root = createRepoRoot()
    baseline(root)
    write(root, 'package/domain-authorization/src/a.ts', 'import {\n  notify,\n} from \'@edaya/notification-templates\'\n')
    write(root, 'package/domain-authorization/src/b.ts', 'const service = await import(\'@edaya/service\')\n')
    const messages = findDependencyGraphViolations(root).map(violation => violation.message)
    expect(messages).toContain('package/domain-authorization/src/a.ts imports @edaya/notification-templates, which @edaya/authorization does not declare')
    expect(messages).toContain('package/domain-authorization/src/b.ts imports @edaya/service, which @edaya/authorization does not declare')
  })

  test('ignores import-like text inside string literals', () => {
    const root = createRepoRoot()
    baseline(root)
    write(root, 'package/domain-authorization/tests/fixture.test.ts', 'writeSource(root, path, \'import { x } from \\\'@edaya/service\\\'\')\n')
    expect(findDependencyGraphViolations(root)).toEqual([])
  })

  test('reports unclassified libraries', () => {
    const root = createRepoRoot()
    baseline(root)
    manifest(root, 'package/adaptor-new', '@edaya/adaptor-new', ['@edaya/core'])
    expect(findDependencyGraphViolations(root).map(violation => violation.label)).toContain('unclassified library')
  })

  test('adaptors may import only types from the service and nothing from authorization', () => {
    const root = createRepoRoot()
    baseline(root)
    write(root, 'package/adaptor-postgres/src/ok.ts', 'import type {\n  SchoolRepositories,\n} from \'@edaya/service\'\n')
    write(root, 'package/adaptor-postgres/tests/ok.test.ts', 'import { AccessPolicies } from \'@edaya/authorization\'\n')
    expect(findDependencyGraphViolations(root)).toEqual([])
    write(root, 'package/adaptor-postgres/src/value.ts', 'import {\n  computeNextRunAt,\n} from \'@edaya/service\'\n')
    write(root, 'package/adaptor-postgres/src/authz.ts', 'import type { Permission } from \'@edaya/authorization\'\n')
    const messages = findDependencyGraphViolations(root).filter(violation => violation.label === 'adaptor imports application runtime values').map(violation => violation.message)
    expect(messages).toHaveLength(2)
    expect(messages.some(message => message.includes('src/value.ts imports values from @edaya/service'))).toBe(true)
    expect(messages.some(message => message.includes('src/authz.ts imports types from @edaya/authorization'))).toBe(true)
  })
})
