import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join, relative, resolve } from 'node:path'

/**
 * Workspace dependency graph rules.
 *
 * `boundaries.ts` inspects import lines; this module inspects the declared
 * `package.json` graph and checks that every internal import is declared.
 * Together they keep the layering in AGENTS.md executable.
 */

const WORKSPACE_ROOTS = ['apps', 'package', 'tooling'] as const
const INTERNAL_SCOPE = /^@(?:edaya|maya-invest)\//
const IGNORED_DIRS = new Set(['node_modules', 'dist', '.turbo', 'generated'])
const SOURCE_FILE = /\.(?:[cm]?ts|tsx)$/

const DOMAIN_LEAVES = ['@edaya/core', '@edaya/account', '@edaya/notification-templates']

/** Production dependencies each library may declare. Apps and tooling are composition roots. */
export const ALLOWED_INTERNAL_DEPENDENCIES: Readonly<Record<string, readonly string[]>> = {
  '@edaya/notification-templates': [],
  '@edaya/account': [],
  '@maya-invest/edaya-api-client': [],
  '@edaya/core': ['@edaya/notification-templates'],
  '@edaya/authorization': ['@edaya/core'],
  '@edaya/service': ['@edaya/authorization', '@edaya/core', '@edaya/notification-templates'],
  '@edaya/adaptor-account': ['@edaya/account'],
  '@edaya/adaptor-auth': [],
  '@edaya/adaptor-auth-better-auth': ['@edaya/account', '@edaya/adaptor-auth'],
  '@edaya/adaptor-cloudflare-email': DOMAIN_LEAVES,
  '@edaya/adaptor-docs': DOMAIN_LEAVES,
  '@edaya/adaptor-fcm': DOMAIN_LEAVES,
  '@edaya/adaptor-import-format': DOMAIN_LEAVES,
  '@edaya/adaptor-local-fs': DOMAIN_LEAVES,
  '@edaya/adaptor-notify': [...DOMAIN_LEAVES, '@edaya/adaptor-cloudflare-email', '@edaya/adaptor-fcm', '@edaya/adaptor-sms'],
  '@edaya/adaptor-postgres': [...DOMAIN_LEAVES, '@edaya/service'], // type-only, enforced below
  '@edaya/adaptor-r2': DOMAIN_LEAVES,
  '@edaya/adaptor-sms': DOMAIN_LEAVES,
  '@edaya/adaptor-whatsapp': DOMAIN_LEAVES,
}

/**
 * Known edges that break the rules above. The list may only shrink: an entry
 * whose edge no longer exists is reported so it gets removed.
 */
export const KNOWN_DEPENDENCY_EXCEPTIONS: readonly { from: string, to: string, reason: string }[] = []

/** Application packages an adaptor may only reference through `import type`. */
const TYPE_ONLY_FOR_ADAPTORS = ['@edaya/service']
/** Application packages an adaptor must not reference at all in production code. */
const FORBIDDEN_FOR_ADAPTORS = ['@edaya/authorization']

// A whole import or re-export statement, possibly spanning lines: its clause (no quotes) and specifier.
const IMPORT_STATEMENT = /^[\t ]*(?:import|export)\b([^'"]*)["'](@(?:edaya|maya-invest)\/[^/"']+)/gm

export interface WorkspacePackage {
  name: string
  directory: string
  dependencies: string[]
  devDependencies: string[]
}

export interface DependencyGraphViolation {
  label: string
  message: string
}

function internalKeys(record: unknown): string[] {
  return Object.keys((record ?? {}) as Record<string, string>).filter(name => INTERNAL_SCOPE.test(name))
}

export function readWorkspacePackages(repoRoot: string): WorkspacePackage[] {
  const packages: WorkspacePackage[] = []
  for (const workspaceRoot of WORKSPACE_ROOTS) {
    const rootDirectory = resolve(repoRoot, workspaceRoot)
    if (!existsSync(rootDirectory))
      continue
    for (const entry of readdirSync(rootDirectory, { withFileTypes: true })) {
      const manifestPath = join(rootDirectory, entry.name, 'package.json')
      if (!entry.isDirectory() || !existsSync(manifestPath))
        continue
      const manifest = JSON.parse(readFileSync(manifestPath, 'utf8')) as Record<string, unknown>
      packages.push({
        name: String(manifest.name),
        directory: `${workspaceRoot}/${entry.name}`,
        dependencies: [...internalKeys(manifest.dependencies), ...internalKeys(manifest.peerDependencies)],
        devDependencies: internalKeys(manifest.devDependencies),
      })
    }
  }
  return packages
}

function* sourceFiles(directory: string): Generator<string> {
  if (!existsSync(directory))
    return
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const fullPath = join(directory, entry.name)
    if (entry.isDirectory()) {
      if (!IGNORED_DIRS.has(entry.name))
        yield* sourceFiles(fullPath)
    }
    else if (entry.isFile() && SOURCE_FILE.test(entry.name) && !entry.name.endsWith('.d.ts')) {
      yield fullPath
    }
  }
}

// Statements only: `import … from`, `export … from`, side-effect `import '…'`, and `import('…')`.
// Import clauses contain no quotes, so `[^'"]*?` spans multi-line clauses without reaching string literals.
const IMPORT_SPECIFIER = /^\s*(?:(?:import|export)\b[^'"]+?\bfrom\s*|import\s*)["'](@(?:edaya|maya-invest)\/[^/"']+)|\bimport\s*\(\s*["'](@(?:edaya|maya-invest)\/[^/"']+)/gm

function importedInternalPackages(filePath: string): Set<string> {
  const names = new Set<string>()
  for (const match of readFileSync(filePath, 'utf8').matchAll(IMPORT_SPECIFIER))
    names.add((match[1] ?? match[2])!)
  return names
}

function isTestFile(relativePath: string): boolean {
  return /(?:^|\/)tests?\//.test(relativePath) || /\.test\.[cm]?tsx?$/.test(relativePath)
}

export function findDependencyGraphViolations(repoRoot: string): DependencyGraphViolation[] {
  const violations: DependencyGraphViolation[] = []
  const packages = readWorkspacePackages(repoRoot)
  const byName = new Map(packages.map(pkg => [pkg.name, pkg]))
  const exceptionKeys = new Set(KNOWN_DEPENDENCY_EXCEPTIONS.map(exception => `${exception.from} -> ${exception.to}`))
  const usedExceptions = new Set<string>()

  for (const pkg of packages) {
    const isLibrary = pkg.directory.startsWith('package/')

    // Libraries never depend on apps or tooling, in any dependency section.
    if (isLibrary) {
      for (const dependency of [...pkg.dependencies, ...pkg.devDependencies]) {
        const target = byName.get(dependency)
        if (target && !target.directory.startsWith('package/')) {
          violations.push({ label: 'library depends on app or tooling', message: `${pkg.name} -> ${dependency} (${target.directory})` })
        }
      }
    }

    // Production edges of libraries follow the allow-list.
    const allowed = ALLOWED_INTERNAL_DEPENDENCIES[pkg.name]
    if (isLibrary && !allowed) {
      violations.push({ label: 'unclassified library', message: `${pkg.name} has no entry in ALLOWED_INTERNAL_DEPENDENCIES` })
    }
    if (allowed) {
      for (const dependency of pkg.dependencies) {
        const key = `${pkg.name} -> ${dependency}`
        if (allowed.includes(dependency))
          continue
        if (exceptionKeys.has(key)) {
          usedExceptions.add(key)
          continue
        }
        violations.push({ label: 'disallowed workspace dependency', message: key })
      }
    }

    // Tooling must not ship apps in production dependencies.
    if (pkg.directory.startsWith('tooling/')) {
      for (const dependency of pkg.dependencies) {
        if (byName.get(dependency)?.directory.startsWith('apps/'))
          violations.push({ label: 'tooling depends on app', message: `${pkg.name} -> ${dependency}` })
      }
    }

    // Adaptors reach the application layer through port types only.
    if (pkg.directory.startsWith('package/adaptor-')) {
      for (const filePath of sourceFiles(resolve(repoRoot, pkg.directory, 'src'))) {
        const relativePath = relative(resolve(repoRoot, pkg.directory), filePath).replaceAll('\\', '/')
        if (isTestFile(relativePath))
          continue
        for (const match of readFileSync(filePath, 'utf8').matchAll(IMPORT_STATEMENT)) {
          const [, clause = '', specifier] = match
          if (!/\bfrom\s*$/.test(clause))
            continue
          const typeOnly = /^\s+type\b/.test(clause)
          if (FORBIDDEN_FOR_ADAPTORS.includes(specifier!) || (TYPE_ONLY_FOR_ADAPTORS.includes(specifier!) && !typeOnly)) {
            violations.push({
              label: 'adaptor imports application runtime values',
              message: `${pkg.directory}/${relativePath} imports ${typeOnly ? 'types' : 'values'} from ${specifier}; adaptors may use only \`import type\` from ${TYPE_ONLY_FOR_ADAPTORS.join(', ')}`,
            })
          }
        }
      }
    }

    // Every internal import must be declared, so hoisting cannot hide an edge.
    const packageDirectory = resolve(repoRoot, pkg.directory)
    for (const filePath of sourceFiles(packageDirectory)) {
      const relativePath = relative(packageDirectory, filePath).replaceAll('\\', '/')
      const declared = new Set(isTestFile(relativePath) ? [...pkg.dependencies, ...pkg.devDependencies] : pkg.dependencies)
      for (const imported of importedInternalPackages(filePath)) {
        if (imported === pkg.name || declared.has(imported))
          continue
        if (!isTestFile(relativePath) && pkg.devDependencies.includes(imported) && !isLibrary)
          continue
        if (!byName.has(imported))
          continue
        violations.push({
          label: 'undeclared workspace import',
          message: `${pkg.directory}/${relativePath} imports ${imported}, which ${pkg.name} does not declare`,
        })
      }
    }
  }

  for (const key of exceptionKeys) {
    if (!usedExceptions.has(key))
      violations.push({ label: 'stale dependency exception', message: `${key} no longer exists; remove it from KNOWN_DEPENDENCY_EXCEPTIONS` })
  }

  return violations
}
