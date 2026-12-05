import { appendFileSync, readFileSync, writeFileSync } from 'node:fs'
import { serve } from '@hono/node-server'
import api from '@/app'
import { runCronHeartbeatWithRuntime } from '@/cron/run-scheduled-cron'
import { publishSchoolChanges, tickScheduler } from '@/cron/scheduler/runtime'
import { getApiRuntime, resetApiRuntimesForTests } from '@/runtime/local/registry'
import { parseRuntimeEnv } from '@/runtime/shared/env'
import { loadLocalProcessEnv } from '@/runtime/shared/env/local-loader'
import { localOperations } from '../../../configuration/local-operations.ts'
import { createAuthEmailSenders } from '../email'
import { createAppLogger } from '../logger'
import { attachIdentityRuntime } from '../runtime'
import { startFixtureBackgroundTasks } from './background'
import { createTestingIdentity } from './composition'
import { parseTestingEnv } from './env'
import { capturedInvitationEmail } from './invitation-email'

/** Disposable identity configuration; only email settings come from local .env. */
export async function startTestingServer(source: Record<string, string | undefined>) {
  if (source.NODE_ENV !== 'test')
    throw new Error('The testing server requires NODE_ENV=test')
  const port = Number(source.EDAYA_TEST_PORT ?? 9999)
  const origin = `http://127.0.0.1:${port}`
  const localEnv = loadLocalProcessEnv()
  const env = parseTestingEnv(source, localEnv)
  const emailLog = createAppLogger({ ...env, LOG_LEVEL: 'warn' })
  const email = createAuthEmailSenders(env, emailLog, { allowTestDelivery: true })
  const clock = source.EDAYA_TEST_CLOCK_FILE
  const policy = source.EDAYA_TEST_POLICY_FILE
  if (clock)
    writeFileSync(clock, '0', { mode: 0o600 })
  if (policy)
    writeFileSync(policy, '[]', { mode: 0o600 })
  const apiEnv = parseRuntimeEnv({ ...localEnv, ...env, LOG_LEVEL: localEnv.LOG_LEVEL ?? 'error', RUNTIME: 'local', API_ORIGIN: origin, PORT: port })
  const mailbox = source.EDAYA_TEST_OTP_FILE
  if (mailbox) {
    apiEnv.EMAIL = { async send(message) {
      // Isolated recipient mailbox. No HTTP capture endpoint or application log.
      const invitation = capturedInvitationEmail(message.text)
      if (invitation)
        appendFileSync(mailbox, `${JSON.stringify({ destination: message.to, channel: 'invitation_email', ...invitation, deliveredAt: Date.now() })}\n`, { mode: 0o600 })
    } }
  }
  const test = await createTestingIdentity(env, {
    emailDelivery: email.sendAuthVerificationOtp,
    operationsScope: localOperations({ ...localEnv, ...env, API_ORIGIN: origin }).scope,
    operationsRootId: localOperations({ ...localEnv, ...env, API_ORIGIN: origin }).rootId,
    warn: message => emailLog.warn({}, message),
    mailbox: source.EDAYA_TEST_OTP_FILE,
    now: clock
      ? () => {
          const offset = Number(readFileSync(clock, 'utf8'))
          if (!Number.isFinite(offset))
            throw new Error('Invalid testing clock')
          return Date.now() + offset
        }
      : undefined,
    privilegedPolicy: policy
      ? { async requiresTotp(accountId) {
          const accounts: unknown = JSON.parse(readFileSync(policy, 'utf8'))
          if (!Array.isArray(accounts) || accounts.some(value => typeof value !== 'string'))
            throw new Error('Invalid testing policy')
          return accounts.includes(accountId)
        } }
      : undefined,
  })
  attachIdentityRuntime(apiEnv, test.runtime)
  const fixtureToken = source.EDAYA_FIXTURE_READY_TOKEN
  // The owned fixture settles queued background work (notifications, outbox, scheduled jobs) once
  // seeding ends, so tests never start while a backlog is processed in one long blocking turn.
  const settle = async () => {
    const runtime = await getApiRuntime(apiEnv)
    const deadline = Date.now() + 10 * 60_000
    let dispatched = 0
    while (Date.now() < deadline) {
      await publishSchoolChanges(runtime)
      const count = await tickScheduler(runtime, Date.now())
      dispatched += count
      if (count === 0)
        return Response.json({ dispatched })
    }
    return Response.json({ dispatched, settled: false }, { status: 504 })
  }
  const server = serve({ hostname: '127.0.0.1', port, fetch: (request) => {
    const path = new URL(request.url).pathname
    if (fixtureToken && path === '/auth/edaya/testing/settle' && request.method === 'POST')
      return request.headers.get('x-edaya-fixture-token') === fixtureToken ? settle() : new Response(null, { status: 403 })
    // Private testing routes exist only in this explicitly isolated entry.
    if (path.startsWith('/auth/edaya/testing/'))
      return test.app.fetch(request, env)
    return api.fetch(request, apiEnv)
  } })
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject)
    server.once('listening', () => {
      server.off('error', reject)
      resolve()
    })
  })
  let stopBackground: (() => Promise<void>) | undefined
  let closing: Promise<void> | undefined
  const close = () => closing ??= (async () => {
    await stopBackground?.()
    await new Promise<void>((resolve, reject) => server.close(() => {
      void resetApiRuntimesForTests().then(() => test.close()).then(resolve, reject)
    }))
  })()
  if (source.EDAYA_FIXTURE_READY_FILE && source.EDAYA_FIXTURE_READY_TOKEN) {
    // HTTP nudges process bounded work batches. The owned fixture also needs
    // subsequent heartbeats to finish grading, billing, imports and documents.
    stopBackground = startFixtureBackgroundTasks(async () => {
      const runtime = await getApiRuntime(apiEnv)
      await runtime.drainAdministration?.()
      // As the local server does in active mode: publish and dispatch what requests queued,
      // including invitations, which are written outside the school transaction.
      if (apiEnv.SCHEDULER_MODE === 'active') {
        await publishSchoolChanges(runtime)
        await tickScheduler(runtime, Date.now())
      }
      const asOf = new Date()
      await runCronHeartbeatWithRuntime(runtime, { asOf, requestIdPrefix: `fixture:${asOf.toISOString()}` })
    }, () => {
      console.error('Owned fixture background processing failed')
      void close().finally(() => process.exit(1))
    })
    writeFileSync(source.EDAYA_FIXTURE_READY_FILE, JSON.stringify({ pid: process.pid, token: source.EDAYA_FIXTURE_READY_TOKEN }), { mode: 0o600 })
  }
  process.once('SIGTERM', () => {
    void close().then(() => process.exit(0))
  })
  process.once('SIGINT', () => {
    void close().then(() => process.exit(0))
  })
  // eslint-disable-next-line no-console -- Local fixture progress.
  console.log(`Testing API listening on ${origin}`)
  return { close }
}
