import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { demoData } from './demo-data.mjs'

const target = 'edaya-staging-rs'
const configPath = 'scripts/wrangler.seed.jsonc'

export function validateTarget() {
  const { services, ...rest } = JSON.parse(readFileSync(configPath, 'utf8'))
  const binding = services?.[0]
  if (
    services?.length !== 1 ||
    binding?.binding !== 'DEMO' ||
    binding.service !== target ||
    binding.entrypoint !== 'DemoSeed' ||
    binding.remote !== true ||
    Object.keys(binding).length !== 4 ||
    rest.name !== 'edaya-seed-cli' ||
    rest.env
  )
    throw Error('Refusing unexpected staging service binding')
}

export function options(args, accounts) {
  const [action, ...flags] = args
  if (!['seed', 'verify', 'reset'].includes(action))
    throw Error('Expected seed, verify or reset')
  if (action !== 'reset' && flags.length)
    throw Error(
      'Unexpected option. Only the configured Rust staging service is supported.',
    )
  if (
    action === 'reset' &&
    (flags.length !== 2 || flags[0] !== '--confirm' || flags[1] !== target)
  )
    throw Error(
      'Reset replaces edits in both demo schools. Use bun run seed:staging:reset --confirm ' +
        target,
    )
  if (accounts === undefined) {
    try {
      accounts = JSON.parse(readFileSync('.local/staging/demo.json', 'utf8'))
    } catch {
      throw Error(
        'Create .local/staging/demo.json with staff, teacher and guardian emails. See STAGING.md.',
      )
    }
  }
  const emails = ['staff', 'teacher', 'guardian'].map((role) => {
    const value = accounts?.[role]
    if (
      typeof value !== 'string' ||
      !/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(value.trim())
    )
      throw Error(
        'Provide a registered ' + role + ' email in .local/staging/demo.json',
      )
    return value.trim().toLowerCase()
  })
  if (new Set(emails).size !== 3)
    throw Error('Choose three different staging accounts')
  return { action, emails }
}

export async function runSeed(service, command) {
  const response = await service.fetch('https://edaya.internal/demo', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ ...command, dataset: await demoData() }),
  })
  const result = await response.json().catch(() => ({}))
  if (
    !response.ok ||
    result.target !== target ||
    result.action !== command.action ||
    result.schools?.length !== 2 ||
    result.portraits !== 30
  ) {
    const reason = result.code || 'seed_failed'
    if (
      reason === 'demo_account_missing' &&
      /^Register and verify the (staff|teacher|guardian) email first$/.test(
        result.message,
      )
    )
      throw Error(result.message + ' on Staging (Rust).')
    throw Error(
      'Staging ' +
        command.action +
        ' failed (HTTP ' +
        response.status +
        ', ' +
        (/^[a-z0-9_]+$/i.test(reason) ? reason : 'unexpected_response') +
        '). See STAGING.md for recovery.',
    )
  }
  return result
}

async function main() {
  validateTarget()
  let accounts
  if (process.env.EDAYA_STAGING_DEMO) {
    try {
      accounts = JSON.parse(process.env.EDAYA_STAGING_DEMO)
    } catch {
      throw Error('Invalid staging demo account mapping')
    }
    delete process.env.EDAYA_STAGING_DEMO
  }
  const command = options(process.argv.slice(2), accounts)
  const { getPlatformProxy } = await import('wrangler')
  const proxy = await getPlatformProxy({
    configPath,
    remoteBindings: true,
    persist: false,
    envFiles: [],
  })
  try {
    const result = await runSeed(proxy.env.DEMO, command)
    console.log(
      target,
      result.action,
      'verified',
      result.portraits,
      'portraits',
    )
    console.table(result.schools)
  } finally {
    await proxy.dispose()
  }
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(resolve(process.argv[1])).href
)
  main().catch((err) => {
    console.error(err.message)
    process.exitCode = 1
  })
