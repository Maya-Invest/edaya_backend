import type { RouteConfig } from '@hono/zod-openapi'
import type { ClientBindingsDocument } from '@maya-invest/edaya-api-client/contract'
import type { Context } from 'hono'
import type { AppBindings } from '@/http/bindings'
import { accountDiagnosticProjectionSchema, accountDiagnosticRequestSchema, auditProjectionSchema, auditQuerySchema, createIntegrationSchema, createSupportCaseSchema, decideSupportGrantSchema, diagnosticProjectionSchema, diagnosticQuerySchema, effectiveSchoolPolicySchema, integrationActionSchema, integrationProjectionSchema, invitationActionSchema, invitationProjectionSchema, issueCreationInvitationSchema, lookupQuery, metricsProjectionSchema, organizationProjectionSchema, pageInput, readSupportSchema, replySupportCaseSchema, requestSupportGrantSchema, retryOperationSchema, revokeAccountSessionsSchema, saveOrganizationSchema, schoolDirectoryQuery, schoolPreferencesProjectionSchema, schoolProjectionSchema, settingsSnapshotSchema, startTransferSchema, supportCaseProjectionSchema, supportGrantProjectionSchema, supportListQuery, supportReadProjectionSchema, updateIntegrationSchema, updateOperatorSchema, updatePlatformSettingsSchema, updateSchoolPolicySchema, updateSchoolPreferencesSchema, updateSupportCaseSchema } from '@edaya/service'
import { createRoute, z } from '@hono/zod-openapi'
import { HTTPException } from 'hono/http-exception'
import { jsonContent } from 'stoker/openapi/helpers'
import { createRouter } from '@/http/create-app'
import { routeErrorResponse } from '@/http/responses'
import { platformUserResponseSchema } from '@/lib/platform/schemas'
import { clientRouteOperation } from '@/lib/school-api/openapi/client-extensions'
import { coreRouteErrorResponses } from '@/lib/school-api/routes/shared'

export const administrationClientBindings: Pick<ClientBindingsDocument, 'authorization' | 'platformUsers'> = { authorization: {}, platformUsers: {} }
const router = createRouter()
const empty = z.object({}).strict()
const accepted = z.object({ accepted: z.boolean() })
type Ctx = Context<AppBindings>
function api(c: Ctx) {
  const actor = c.var.actor
  if (!actor)
    throw new HTTPException(401)
  return c.var.schoolApp.administration(actor)
}
function schoolId(c: Ctx) {
  const actor = c.var.actor
  if (!actor || actor.kind === 'platform' || actor.kind === 'system' || actor.kind === 's2s')
    throw new HTTPException(403)
  return actor.schoolId
}
function route<I extends z.ZodTypeAny, O extends z.ZodTypeAny>(key: string, path: string, input: I, output: O, run: (c: Ctx, input: z.output<I>) => Promise<unknown>, namespace: keyof typeof administrationClientBindings = 'platformUsers') {
  const name = key[0]!.toUpperCase() + key.slice(1)
  administrationClientBindings[namespace][key] = { method: 'POST', path, requestSchemaName: `${name}Request`, responseSchemaName: `${name}Response` }
  const specification: RouteConfig = createRoute({ method: 'post', path: `/core/${path}`, tags: ['Administration'], ...clientRouteOperation({ namespace, clientKey: key, path, requestSchemaName: `${name}Request`, responseSchemaName: `${name}Response` }), request: { body: jsonContent(input.openapi(`${name}Request`), 'Validated administration request') }, responses: { 200: jsonContent(output.openapi(`${name}Response`), 'Administration result'), ...coreRouteErrorResponses } })
  router.openapi(specification, async (c) => {
    c.header('Cache-Control', 'no-store')
    try {
      const result = output.parse(await run(c, input.parse(await c.req.json())))
      return c.json(result, 200)
    }
    catch (error) {
      const response = routeErrorResponse(c, error)
      if (c.var.actor) {
        try {
          await api(c).operations.recordFailure(`administration.${key}`, response.status === 403 ? 'denied' : 'failed')
        }
        catch {
          c.var.logger?.error({ event: 'administration.audit_failure' }, 'Administration failure audit unavailable')
        }
      }
      return response
    }
  })
}
route('updateOperator', 'platform/operators/update', updateOperatorSchema, platformUserResponseSchema, (c, input) => api(c).operators.update(input))
route('getSettings', 'platform/settings/get', empty, settingsSnapshotSchema, c => api(c).settings.read())
route('updateSettings', 'platform/settings/update', updatePlatformSettingsSchema, settingsSnapshotSchema, (c, input) => api(c).settings.update(input))
route('lookupSchools', 'platform/schools/lookup', lookupQuery, z.object({ items: z.array(schoolProjectionSchema.pick({ id: true, name: true, shortName: true, city: true, country: true })), total: z.number(), offset: z.number() }), (c, input) => api(c).schools.lookup(input))
route('getAttention', 'platform/metrics/attention', empty, z.object({ jobs: z.number().nullable(), schools: z.number().nullable(), support: z.number().nullable() }), c => api(c).operations.attention())
route('getDeliveryTrend', 'platform/metrics/deliveries', z.object({ days: z.union([z.literal(7), z.literal(30)]) }), z.object({ from: z.string(), to: z.string(), daily: z.array(z.object({ date: z.string(), total: z.number(), failed: z.number(), uncertain: z.number(), summaryOnly: z.number() })) }), (c, input) => {
  if (c.var.actor?.kind !== 'platform')
    throw new HTTPException(403)
  return c.var.schoolApp.deliveryTrend(c.var.actor, input.days)
})
route('listSchools', 'platform/schools/list', schoolDirectoryQuery, z.object({ items: z.array(schoolProjectionSchema), total: z.number(), offset: z.number() }), (c, input) => api(c).schools.list(input))
route('updateSchool', 'platform/schools/update', updateSchoolPolicySchema, schoolProjectionSchema, (c, input) => api(c).schools.update(input))
route('listOrganizations', 'platform/organizations/list', pageInput, z.object({ items: z.array(organizationProjectionSchema), offset: z.number() }), (c, input) => api(c).schools.organizations(input))
route('saveOrganization', 'platform/organizations/save', saveOrganizationSchema, organizationProjectionSchema, (c, input) => api(c).schools.saveOrganization(input))
route('listCreationInvitations', 'platform/creation-invitations/list', pageInput, z.object({ items: z.array(invitationProjectionSchema) }), async (c, input) => ({ items: await api(c).invitations.list(input) }))
route('issueCreationInvitation', 'platform/creation-invitations/issue', issueCreationInvitationSchema, invitationProjectionSchema, (c, input) => api(c).invitations.issue(input))
route('actCreationInvitation', 'platform/creation-invitations/act', invitationActionSchema, invitationProjectionSchema, (c, input) => api(c).invitations.act(input))
route('listSupportCases', 'platform/support/list', supportListQuery, z.object({ items: z.array(supportCaseProjectionSchema) }), async (c, input) => ({ items: await api(c).support.list(input) }))
route('createSupportCase', 'platform/support/create', createSupportCaseSchema, supportCaseProjectionSchema, (c, input) => api(c).support.create(input))
route('updateSupportCase', 'platform/support/update', updateSupportCaseSchema, supportCaseProjectionSchema, (c, input) => api(c).support.update(input))
route('replySupportCase', 'platform/support/reply', replySupportCaseSchema, supportCaseProjectionSchema, (c, input) => api(c).support.reply(input))
route('listSupportGrants', 'platform/support/grants', pageInput, z.object({ items: z.array(supportGrantProjectionSchema) }), async (c, input) => ({ items: await api(c).support.grants(input) }))
route('requestSupportGrant', 'platform/support/request-access', requestSupportGrantSchema, supportGrantProjectionSchema, (c, input) => api(c).support.requestGrant(input))
route('decideSupportGrant', 'platform/support/decide-access', decideSupportGrantSchema, supportGrantProjectionSchema, (c, input) => api(c).support.decideGrant(input))
route('readSupport', 'platform/support/read', readSupportSchema, supportReadProjectionSchema, (c, input) => api(c).support.read(input))
route('listActivity', 'platform/activity/list', auditQuerySchema, z.object({ items: z.array(auditProjectionSchema) }), async (c, input) => ({ items: await api(c).operations.audit(input) }))
route('getMetrics', 'platform/metrics/get', empty, metricsProjectionSchema, c => api(c).operations.metrics())
route('listOperations', 'platform/operations/list', diagnosticQuerySchema, z.object({ items: z.array(diagnosticProjectionSchema) }), async (c, input) => ({ items: await api(c).operations.diagnostics(input) }))
route('retryOperation', 'platform/operations/retry', retryOperationSchema, accepted, (c, input) => api(c).operations.retry(input))
route('inspectAccount', 'platform/accounts/inspect', accountDiagnosticRequestSchema, accountDiagnosticProjectionSchema, async (c, input) => {
  if (!c.var.actor)
    throw new HTTPException(401)
  const identity = await c.var.apiRuntime!.getIdentityRuntime!()
  return c.var.schoolApp.administration(c.var.actor, identity.administration).operations.account(input)
})
route('revokeAccountSessions', 'platform/accounts/revoke-sessions', revokeAccountSessionsSchema, z.object({ eventId: z.string(), auditProjectionPending: z.boolean() }), async (c, input) => {
  if (!c.var.actor)
    throw new HTTPException(401)
  const identity = await c.var.apiRuntime!.getIdentityRuntime!()
  return c.var.schoolApp.administration(c.var.actor, identity.administration).operations.revokeAccountSessions(input)
})
route('schoolCapabilities', 'school-administration/capabilities', empty, effectiveSchoolPolicySchema, async (c) => {
  const actor = c.var.actor
  if (!actor || actor.kind === 'platform')
    throw new HTTPException(403)
  return c.var.schoolApp.administrationPolicy.school(actor.schoolId)
}, 'authorization')
route('schoolPreferences', 'school-administration/preferences/get', empty, schoolPreferencesProjectionSchema, c => api(c).settings.preferences(schoolId(c)), 'authorization')
route('updateSchoolPreferences', 'school-administration/preferences/update', updateSchoolPreferencesSchema, schoolPreferencesProjectionSchema, (c, input) => api(c).settings.updatePreferences(schoolId(c), input), 'authorization')
route('listOwnershipTransfers', 'school-administration/ownership/list', empty, z.object({ items: z.array(invitationProjectionSchema) }), async c => ({ items: await api(c).invitations.transfers(schoolId(c)) }), 'authorization')
route('startOwnershipTransfer', 'school-administration/ownership/start', startTransferSchema, invitationProjectionSchema, (c, input) => api(c).invitations.transfer(schoolId(c), input), 'authorization')
route('actOwnershipTransfer', 'school-administration/ownership/act', invitationActionSchema, invitationProjectionSchema, (c, input) => api(c).invitations.act(input, 'ownership-transfer', schoolId(c)), 'authorization')
route('schoolSupportContext', 'school-administration/support/context', empty, z.object({ schoolId: z.string(), isOwner: z.boolean(), active: z.boolean() }), c => api(c).support.schoolContext(schoolId(c)), 'authorization')
route('schoolSupportCases', 'school-administration/support/list', pageInput, z.object({ items: z.array(supportCaseProjectionSchema) }), async (c, input) => ({ items: await api(c).support.list(input, schoolId(c)) }), 'authorization')
route('createSchoolSupportCase', 'school-administration/support/create', createSupportCaseSchema.omit({ schoolId: true }), supportCaseProjectionSchema, (c, input) => api(c).support.create({ ...input, schoolId: schoolId(c) }), 'authorization')
route('replySchoolSupportCase', 'school-administration/support/reply', replySupportCaseSchema.omit({ internal: true }), supportCaseProjectionSchema, (c, input) => api(c).support.reply({ ...input, internal: false }), 'authorization')
route('schoolSupportGrants', 'school-administration/support/grants', pageInput, z.object({ items: z.array(supportGrantProjectionSchema) }), async (c, input) => ({ items: await api(c).support.grants(input, schoolId(c)) }), 'authorization')
route('decideSchoolSupportGrant', 'school-administration/support/decide-access', decideSupportGrantSchema, supportGrantProjectionSchema, (c, input) => api(c).support.decideGrant(input), 'authorization')
route('listIntegrations', 'platform/integrations/list', diagnosticQuerySchema, z.object({ items: z.array(integrationProjectionSchema), offset: z.number() }), (c, input) => api(c).integrations.list(input))
route('createIntegration', 'platform/integrations/create', createIntegrationSchema, integrationProjectionSchema.extend({ apiKey: z.string() }), (c, input) => api(c).integrations.create(input))
route('updateIntegration', 'platform/integrations/update', updateIntegrationSchema, integrationProjectionSchema, (c, input) => api(c).integrations.update(input))
route('rotateIntegration', 'platform/integrations/rotate', integrationActionSchema, integrationProjectionSchema.extend({ apiKey: z.string() }), (c, input) => api(c).integrations.rotate(input))
route('revokeIntegration', 'platform/integrations/revoke', integrationActionSchema, integrationProjectionSchema, (c, input) => api(c).integrations.revoke(input))
export default router
