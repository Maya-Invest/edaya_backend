// Private service binding for the independent EDaya account runtime.
// Do not mount these methods on the public identity router.
import { teacherCode } from './teacher-codes'
import { createAccountDirectory } from '../../edaya_backend/apps/api/src/identity/directory'
import type { IdentityRuntime } from '../../edaya_backend/apps/api/src/identity/runtime'

type ProjectEvent = Parameters<
  IdentityRuntime['administration']['projectEvents']
>[0]
export function accountBinding(
  runtime: IdentityRuntime,
  project: ProjectEvent,
) {
  const directory = createAccountDirectory(async () => runtime)
  return async function dispatch(request: Request) {
    if (request.method !== 'POST') return new Response(null, { status: 405 })
    const path = new URL(request.url).pathname
    if (path === '/quick-code') return teacherCode(runtime, request)
    if (path === '/inspect') {
      const { email } = (await request.json()) as { email: string }
      return Response.json((await runtime.administration.find(email)) ?? null)
    }
    if (path === '/revoke') {
      const { operator, command } = (await request.json()) as {
        operator: string
        command: { requestId: string; subjectId: string; reason: string }
      }
      try {
        const result = await runtime.administration.revokeSessions({
          ...command,
          operatorId: operator,
        })
        try {
          await runtime.administration.projectEvents(project)
          return Response.json({ ...result, auditProjectionPending: false })
        } catch {
          return Response.json({ ...result, auditProjectionPending: true })
        }
      } catch (error) {
        return new Response(null, {
          status:
            error instanceof Error &&
            error.message === 'ACCOUNT_COMMAND_CONFLICT'
              ? 409
              : 500,
        })
      }
    }
    if (path === '/contacts') {
      const { subjectId } = (await request.json()) as { subjectId: string }
      const contact = await directory.resolveBySubjectId(subjectId)
      return Response.json(contact?.identifiers ?? [])
    }
    if (path === '/primary') {
      const account = (await request.json()) as { subjectId: string }
      const contact = await directory.resolveBySubjectId(account.subjectId)
      return Response.json({
        email: contact?.email ?? null,
        phone: contact?.phone ?? null,
        methods: [],
      })
    }
    if (path === '/contact-code') {
      const { kind, destination, code, challenge, locale } =
        (await request.json()) as {
          kind: 'email' | 'phone'
          destination: string
          code: string
          challenge: string
          locale: 'fr' | 'en'
        }
      await runtime.sendContactCode(kind, destination, code, challenge, locale)
      return new Response(null, { status: 204 })
    }
    return new Response(null, { status: 404 })
  }
}
// Supply this callback as notificationLanguageSync to the identity runtime.
// Its retry queue owns a change until Platform has stored it durably.
export function languageSync(
  platform: () => {
    fetch: (url: string, init: RequestInit) => Promise<Response>
  },
) {
  return async (change: {
    accountId: string
    locale: 'fr' | 'en' | null
    version: number
  }) => {
    const response = await platform().fetch('https://edaya.internal/dispatch', {
      method: 'POST',
      body: JSON.stringify({
        path: 'internal-language-copy',
        method: 'POST',
        principal: { subject: change.accountId, assurance: 'verified' },
        body: change,
      }),
    })
    if (!response.ok) throw new Error('Language projection failed')
  }
}
// Pass this as privilegedPolicy to createIdentityRuntime using the same flag as the Worker.
export function privilegedPolicy(
  platform: () => {
    fetch: (url: string, init: RequestInit) => Promise<Response>
  },
  enabled: boolean,
) {
  return {
    async requiresTotp(subject: string) {
      if (!enabled) return false
      const result = await platform().fetch('https://edaya.internal/dispatch', {
        method: 'POST',
        body: JSON.stringify({
          method: 'GET',
          path: 'internal-account-privileges',
          principal: { subject, assurance: 'verified' },
          body: null,
        }),
      })
      if (!result.ok) throw new Error('Could not check account privileges')
      const required = await result.json()
      if (typeof required !== 'boolean')
        throw new Error('Expected a privilege decision')
      return required
    },
  }
}
