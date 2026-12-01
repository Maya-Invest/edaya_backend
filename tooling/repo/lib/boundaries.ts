import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs'
import { join, relative, resolve } from 'node:path'

const IGNORED_DIRS = new Set(['node_modules', 'dist', '.svelte-kit'])

/** Every library package with production sources; new packages are covered automatically. */
const LIBRARY_PACKAGES = readdirSync(resolve(import.meta.dirname, '../../../package'), { withFileTypes: true })
  .filter(entry => entry.isDirectory() && existsSync(resolve(import.meta.dirname, '../../../package', entry.name, 'src')))
  .map(entry => entry.name)
  .sort()

export interface BoundaryCheck {
  label: string
  pattern: RegExp
  searchPath: string
  excludePath?: string
  /** Files whose repo-relative path matches are exempt, for rules that allow one designated file per folder. */
  excludeFile?: RegExp
}

export interface BoundaryViolation {
  label: string
  matches: string[]
}

export const IMPORT_BOUNDARY_CHECKS: BoundaryCheck[] = [
  ...['adaptor-sms', 'adaptor-whatsapp', 'adaptor-cloudflare-email', 'adaptor-fcm'].map(name => ({
    label: 'delivery adapters depend only on their contracts and private clients',
    pattern: /from ["'](?:@edaya\/(?:adaptor-|service|authorization)|drizzle-orm|pg["'/]|@\/|[^"']*(?:apps|tooling)\/)/,
    searchPath: `package/${name}/src`,
  })),
  {
    label: 'notification template catalog stays dependency-free',
    pattern: /(?:from\s+|import\s*\()["'](?:@edaya\/|@maya-invest\/|zod|hono|drizzle-orm|pg["'/]|cloudflare:|node:|@\/|[^"']*(?:apps|tooling)\/)/,
    searchPath: 'package/notification-templates/src',
  },
  ...['domain-account', 'domain-core', 'domain-authorization', 'domain-service'].map(name => ({
    label: 'domain imports infrastructure or transport',
    pattern: /(?:from\s+|import\s*\()["'](?:@edaya\/adaptor-|hono|@hono\/|exceljs|xlsx|drizzle-orm|pg["'/]|cloudflare:|[^"']*(?:apps|tooling)\/)/,
    searchPath: `package/${name}/src`,
  })),
  {
    label: 'import format adapter calls application workflows',
    pattern: /(?:from\s+|import\s*\()["'](?:@edaya\/(?:service|authorization)|[^"']*(?:apps|tooling|domain-service|domain-authorization)\/)/,
    searchPath: 'package/adaptor-import-format/src',
  },
  ...['documents/assembly', 'family-feedback/compute-campaign-aggregates.ts', 'finance/load-finance-reconciliation.ts', 'scheduling/materialize-occurrences.ts'].map(path => ({
    label: 'extracted business operation imports the broad service or escapes repository dependencies',
    pattern: /\bBaseSchoolService\b|repositories\s*:\s*SchoolRepositories\b|DocumentAssemblyContext<\s*keyof\s+SchoolRepositories/,
    searchPath: `package/domain-service/src/capabilities/${path}`,
  })),
  // Use cases live in capabilities/<area>/; the service layer keeps only wiring (commands, entities, runtime).
  {
    label: 'code imports a legacy services workflow or query module',
    pattern: /from ['"][^'"]*\bsrc\/services\/(?:workflows|queries)\/|from ['"](?:\.\.\/)+services\/(?:workflows|queries)\//,
    searchPath: 'package/domain-service/src',
  },
  {
    label: 'service layer reintroduces a workflow or query module',
    pattern: /from ['"]\.{1,2}\/(?:workflows|queries)\//,
    searchPath: 'package/domain-service/src/services',
  },
  {
    // Capabilities declare their repositories; only the generic import engine addresses repositories by key.
    // The type-aware check in package/domain-service/tests/services/capability-repository-dependencies.test.ts covers standalone functions.
    label: 'capability bypasses its explicit repository dependencies',
    pattern: /this\.baseService\.repositories|this\.base\.repositories/,
    searchPath: 'package/domain-service/src/capabilities',
    excludePath: 'package/domain-service/src/capabilities/imports',
  },
  {
    // Each capability reaches authorization through its own access.ts, so a policy change touches one file per area.
    label: 'capability imports @edaya/authorization outside its access.ts',
    pattern: /from ['"]@edaya\/authorization['"]/,
    searchPath: 'package/domain-service/src/capabilities',
    excludeFile: /\/capabilities\/[^/]+\/access\.ts$/,
  },
  {
    label: 'runtime imports http',
    pattern: /from ["']@\/http\/(?!bindings)/,
    searchPath: 'apps/api/src/runtime',
  },
  {
    label: 'api imports repository tooling',
    pattern: /from ["'](?:@edaya\/(?:repo|client-codegen|db-migrate|identity-migrate)|[^"']*tooling\/repo\/)/,
    searchPath: 'apps/api/src',
  },
  ...LIBRARY_PACKAGES.map(name => ({
    label: 'library imports an app or tooling by path',
    pattern: /(?:from\s+|import\s*\()["'](?:@\/|[^"']*\/(?:apps|tooling)\/)/,
    searchPath: `package/${name}/src`,
  })),
  ...[...LIBRARY_PACKAGES.map(name => `package/${name}/src`), 'apps/api/src'].map(searchPath => ({
    label: 'production code imports test doubles',
    pattern: /(?:from\s+|import\s*\()["']@edaya\/core\/testing["']/,
    searchPath,
    excludePath: 'apps/api/src/identity/tests',
  })),
  {
    label: 'school imports adaptor-auth',
    pattern: /from ["'](?:@edaya\/(?:adaptor-auth|adaptor-account|account)|better-auth)/,
    searchPath: 'apps/api/src',
    excludePath: 'apps/api/src/identity',
  },
  ...['domain-core', 'domain-authorization', 'domain-service', 'adaptor-postgres', 'adaptor-notify', 'adaptor-docs', 'adaptor-r2', 'adaptor-local-fs', 'api-client'].map(name => ({
    label: 'school packages import provider authentication internals',
    pattern: /from ["'](?:@edaya\/adaptor-auth|better-auth)/,
    searchPath: `package/${name}/src`,
  })),
  {
    label: 'Account domain imports a framework or adapter',
    pattern: /from ["'](?:@edaya\/adaptor-|better-auth|hono|drizzle-orm|@\/)/,
    searchPath: 'package/domain-account/src',
  },
]

function* walkFiles(directory: string): Generator<string> {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const fullPath = join(directory, entry.name)
    if (entry.isDirectory()) {
      if (!IGNORED_DIRS.has(entry.name)) {
        yield* walkFiles(fullPath)
      }
      continue
    }

    if (entry.isFile()) {
      yield fullPath
    }
  }
}

function findMatchesInFile(
  filePath: string,
  pattern: RegExp,
  repoRoot: string,
): string[] {
  const lines = readFileSync(filePath, 'utf8').split('\n')
  const relativePath = relative(repoRoot, filePath).replaceAll('\\', '/')

  return lines.flatMap((line, index) => (
    pattern.test(line) ? [`${relativePath}:${index + 1}:${line}`] : []
  ))
}

export function findBoundaryViolations(
  checks: BoundaryCheck[],
  repoRoot: string,
): BoundaryViolation[] {
  return checks.flatMap((check) => {
    const searchDirectory = resolve(repoRoot, check.searchPath)
    if (!existsSync(searchDirectory)) {
      return []
    }
    const excludedPrefix = check.excludePath
      ? `${resolve(repoRoot, check.excludePath).replaceAll('\\', '/')}/`
      : undefined
    const matches = (statSync(searchDirectory).isFile() ? [searchDirectory] : [...walkFiles(searchDirectory)]).filter(filePath => !excludedPrefix || !filePath.replaceAll('\\', '/').startsWith(excludedPrefix)).filter(filePath => !check.excludeFile?.test(filePath.replaceAll('\\', '/'))).flatMap(filePath => (
      findMatchesInFile(filePath, check.pattern, repoRoot)
    ))

    return matches.length > 0 ? [{ label: check.label, matches }] : []
  })
}
