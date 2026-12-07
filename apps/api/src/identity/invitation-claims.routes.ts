import type { Context } from 'hono'
import type { AppBindings } from '@/http/bindings'
import { AuthError } from '@edaya/account'
import { AccountInvitationKind } from '@edaya/core'
import { createRoute, z } from '@hono/zod-openapi'
import { jsonContent } from 'stoker/openapi/helpers'
import { createRouter } from '@/http/create-app'
import { routeErrorResponse } from '@/http/responses'
import { AuthTermsAcceptance } from '@/identity/contracts'
import { assertAuthRequest, authCookieName, authCredential } from '@/identity/request-policy'
import { clientRouteOperation } from '@/lib/school-api/openapi/client-extensions'
import { coreRouteErrorResponses } from '@/lib/school-api/routes/shared'
import { invitationSecurity } from '@/runtime/shared/invitation-security'

import { completeInvitation, reviewInvitation } from './invitation-claims'

const router = createRouter()
const verify = z.object({ token: z.string().trim().min(16).max(256) }).strict().openapi('VerifyInvitationClaim')
const complete = z.object({ claim: z.string().max(2048), requestId: z.string().uuid(), termsAcceptance: AuthTermsAcceptance.optional(), authenticatorCode: z.string().regex(/^\d{6}$/).optional() }).strict().openapi('CompleteInvitationClaim')
const review = z.object({ claim: z.string(), expiresAt: z.number(), schoolName: z.string(), kind: z.union([z.nativeEnum(AccountInvitationKind), z.enum(['school-creation', 'school-ownership'])]), maskedContact: z.string(), action: z.enum(['register', 'sign_in', 'switch_account', 'accept']), currentAccountMaskedContact: z.string().optional() }).openapi('InvitationClaimReview')
const result = z.object({ state: z.enum(['accepted', 'enrollment_required']), secret: z.string().optional(), token: z.string().optional(), recoveryCodes: z.array(z.string()).optional(), kind: z.union([z.nativeEnum(AccountInvitationKind), z.enum(['school-creation', 'school-ownership'])]), schoolId: z.string().optional(), creationInvitationId: z.string().optional() }).openapi('InvitationClaimResult')

function operation(action: string, clientKey: string, requestSchemaName: string, responseSchemaName: string) {
  const path = `public/invitation-claims/${action}`
  return { path: `/${path}`, tags: ['Public Invitations'], ...clientRouteOperation({ namespace: 'public', clientKey, path, basePath: 'root', requestSchemaName, responseSchemaName }) }
}

async function context(c: Context<AppBindings>) {
  c.header('Cache-Control', 'no-store')
  const identity = await c.var.apiRuntime!.getIdentityRuntime!()
  assertAuthRequest(c.req.raw, identity.env)
  const credential = authCredential(c.req.raw, identity.env)
  const session = credential ? await identity.accounts.getSession(credential) : undefined
  if (session?.session.teacherScope)
    throw new AuthError('standard_sign_in_required', 403)
  return { identity, session, security: invitationSecurity(c.env), school: c.var.schoolApp }
}
function failure(c: Context<AppBindings>, error: unknown) {
  if (error instanceof AuthError)
    return c.json({ code: error.code, message: error.code.replaceAll('_', ' ') }, error.status as 400)
  if (error instanceof Error && ['AuthorizationError', 'BusinessRuleViolationError', 'DomainValidationError'].includes(error.name))
    return routeErrorResponse(c, error)
  return c.json({ message: 'Invitation unavailable' }, 500)
}

router.openapi(createRoute({ method: 'post', ...operation('verify', 'verifyInvitationClaim', 'VerifyInvitationClaim', 'InvitationClaimReview'), request: { body: jsonContent(verify, 'Invitation link token') }, responses: { 200: jsonContent(review, 'Invitation ready for review'), ...coreRouteErrorResponses } }), async (c) => {
  try {
    const { token } = c.req.valid('json')
    const ctx = await context(c)
    const ip = c.env.RUNTIME === 'worker' ? c.req.header('cf-connecting-ip') ?? 'unknown' : 'local'
    return c.json(await reviewInvitation(ctx, token, ip), 200)
  }
  catch (error) { return failure(c, error) }
})

router.openapi(createRoute({ method: 'post', ...operation('complete', 'completeInvitationClaim', 'CompleteInvitationClaim', 'InvitationClaimResult'), request: { body: jsonContent(complete, 'Confirmed invitation') }, responses: { 200: jsonContent(result, 'Acceptance or required enrollment'), ...coreRouteErrorResponses } }), async (c) => {
  try {
    const input = c.req.valid('json')
    const ctx = await context(c)
    const { body, created } = await completeInvitation(ctx, input)
    if (created) {
      const secure = new URL(ctx.identity.env.BETTER_AUTH_URL).protocol === 'https:'
      c.header('Set-Cookie', `${authCookieName(ctx.identity.env)}=${created.credential}; Path=/; HttpOnly; SameSite=Lax; Max-Age=${Math.max(0, Math.floor((created.session.expiresAt - Date.now()) / 1000))}${secure ? '; Secure' : ''}`)
    }
    return c.json({ ...body, ...(created && c.req.header('x-edaya-client') === 'native' ? { token: created.credential } : {}) }, 200)
  }
  catch (error) { return failure(c, error) }
})
export default router
