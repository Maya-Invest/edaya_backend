/** Explicit cross-repository browser qualification; excluded from ordinary backend suites. */
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'
import { MessageDelivery, MessageDeliveryRecipientKind, MessageDeliveryStatus, School } from '@edaya/core'
import { expect, test } from 'bun:test'
import { createCoreRouteTestApp } from '../support/api-route-harness'

test('admin browser journeys against disposable Account and School databases', async () => {
  const directory = mkdtempSync(join(tmpdir(), 'edaya-admin-browser-'))
  let context: Awaited<ReturnType<typeof createCoreRouteTestApp>> | undefined
  const frontend = 'http://127.0.0.1:14176'
  const schoolFrontend = 'http://127.0.0.1:14177'
  const capturedMail = new Map<string, { token: string, kind: string }>()
  let handler: (request: Request) => Promise<Response> = async () => new Response('Starting', { status: 503 })
  const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch: request => handler(request) })
  const origin = `http://127.0.0.1:${server.port}`
  let child: ReturnType<typeof Bun.spawn> | undefined
  try {
    context = await createCoreRouteTestApp({ identity: 'live', autoCleanup: false, env: {
      RUNTIME: 'local',
      DATABASE_URL: `pglite:${join(directory, 'school')}`,
      API_ORIGIN: origin,
      TRUSTED_ORIGINS: `${frontend},${schoolFrontend}`,
      PLATFORM_BOOTSTRAP_EMAILS: 'admin@edaya.test',
      ALLOW_PUBLIC_ACCOUNT_REGISTRATION: true,
      AUTH_TERMS_MODE: 'off',
      REQUIRE_PRIVILEGED_TOTP: false,
      LOG_LEVEL: 'silent',
    } })
    await context.application.repositories.schools.save(new School({ id: 'browser-school', name: 'Browser School', ownerSubjectId: 'fixture-owner', shortName: 'BROWSER', timeZone: 'UTC', financeCurrency: 'USD' }))
    await context.application.repositories.messageDeliveries.save(new MessageDelivery({
      id: 'browser-delivery',
      schoolId: 'browser-school',
      subjectId: 'browser-recipient',
      recipientKind: MessageDeliveryRecipientKind.Staff,
      recipientId: 'browser-staff',
      eventKey: 'incident.recorded',
      sourceKey: 'browser:delivery',
      title: 'Browser notification',
      body: 'Fixture notification',
      status: MessageDeliveryStatus.Sent,
      sentAt: new Date(),
    }))
    const drain = context.runtime.drainNotifications?.bind(context.runtime)
    context.runtime.drainNotifications = async () => {
      await context!.application.drainAdministrationMail({ async send(input) {
        capturedMail.set(input.email, { token: input.token, kind: input.kind })
      } })
      await drain?.()
    }
    // CORS is provided by the production host; the route harness has no host middleware.
    handler = async (request) => {
      if (new URL(request.url).pathname === '/__fixture/invitation-mail' && request.method === 'POST') {
        const { email } = await request.json() as { email: string }
        await context!.application.drainAdministrationMail({ async send(input) {
          capturedMail.set(input.email, { token: input.token, kind: input.kind })
        } })
        return Response.json(capturedMail.get(email) ?? null)
      }
      if (new URL(request.url).pathname === '/__fixture/require-mfa' && request.method === 'POST') {
        context!.env.REQUIRE_PRIVILEGED_TOTP = true
        context!.runtime.env.REQUIRE_PRIVILEGED_TOTP = true
        return Response.json({ enabled: true })
      }
      const response = request.method === 'OPTIONS' ? new Response(null, { status: 204 }) : await context!.app.fetch(request)
      if ([frontend, schoolFrontend].includes(request.headers.get('origin') ?? '')) {
        response.headers.set('Access-Control-Allow-Origin', request.headers.get('origin')!)
        response.headers.set('Access-Control-Allow-Credentials', 'true')
        response.headers.set('Access-Control-Allow-Headers', 'content-type,authorization,x-actor-kind,x-actor-id,x-school-id,x-academic-year-id,x-request-id')
        response.headers.set('Access-Control-Allow-Methods', 'GET,POST,OPTIONS')
      }
      return response
    }
    const runner = process.env.EDAYA_ADMIN_RUNNER
      ?? fileURLToPath(new URL('../../../../../edaya_frontend/apps/webapp/scripts/webadmin-integration.ts', import.meta.url).href)
    child = Bun.spawn(['bun', runner], {
      env: { ...process.env, EDAYA_ADMIN_FIXTURE_API: origin },
      stdout: 'inherit',
      stderr: 'inherit',
    })
    expect(await child.exited).toBe(0)
  }
  finally {
    child?.kill()
    server.stop(true)
    await context?.runtime.close()
    rmSync(directory, { recursive: true, force: true })
  }
}, 600_000)
