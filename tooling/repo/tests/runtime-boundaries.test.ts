import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { describe, expect, test } from 'bun:test'
import { findRuntimeBoundaryViolations } from '../lib/runtime-boundaries.ts'

const VALID_WRANGLER = `{
  "keep_vars": true,
  "main": "src/entries/worker.ts",
  "env": { "staging": {}, "prod": {} },
  "compatibility_date": "2026-03-24",
  "browser": {
    "binding": "BROWSER"
  },
  "triggers": {
    "crons": [
      "*/5 * * * *"
    ]
  },
  "queues": {
    "producers": [
      {
        "binding": "CRON_JOBS",
        "queue": "edaya-cron-jobs"
      }
    ]
  }
}`

describe('findRuntimeBoundaryViolations', () => {
  function writeFile(root: string, relativePath: string, contents: string): void {
    const filePath = join(root, relativePath)
    mkdirSync(join(filePath, '..'), { recursive: true })
    writeFileSync(filePath, contents)
  }

  function writeBaselineRepoFiles(root: string): void {
    writeFile(root, 'apps/api/config.local.jsonc', '{"RUNTIME":"local","DATABASE_URL":"pglite:.data/school"}')
    writeFile(root, 'apps/api/config.staging.jsonc', '{"API_ORIGIN":"https://staging.example.com"}')
    writeFile(root, 'apps/api/config.production.jsonc', '{"API_ORIGIN":"https://example.com"}')
    writeFile(root, 'apps/api/wrangler.jsonc', VALID_WRANGLER)
    writeFile(root, 'apps/api/src/runtime/local/school-database.ts', 'export async function createSchoolDatabase() {}\n')
    writeFile(root, 'tooling/repo/dev/start-local-dev.ts', 'const filters = ["@edaya/api", "local file server"]\n')
  }

  test('reports no violations for the current repo', () => {
    const repoRoot = join(import.meta.dirname, '../../..')
    expect(findRuntimeBoundaryViolations(repoRoot)).toEqual([])
  })

  test('rejects a Postgres URL in tracked local configuration', () => {
    const root = mkdtempSync(join(tmpdir(), 'edaya-runtime-boundary-'))
    try {
      writeBaselineRepoFiles(root)
      writeFile(root, 'apps/api/config.local.jsonc', '{"RUNTIME":"local","DATABASE_URL":"postgres://localhost/edaya"}')

      expect(findRuntimeBoundaryViolations(root)).toEqual([{
        label: 'local configuration',
        message: 'Invalid config.local.jsonc or secrets.json.example',
      }])
    }
    finally {
      rmSync(root, { recursive: true, force: true })
    }
  })
})
