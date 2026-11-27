import { createRoute, z } from "@hono/zod-openapi";
import { jsonContent } from "stoker/openapi/helpers";
import { BusinessPreferenceWorkflow } from "@edaya/service";
import { createRouter } from "@/http/create-app";
import { routeErrorResponse, unauthorizedResponse } from "@/http/responses";
import { clientRouteOperation } from "@/lib/school-api/openapi/client-extensions";
import { coreRouteErrorResponses } from "@/lib/school-api/routes/shared";

const router = createRouter();
const method = z.enum(["sms", "whatsapp"]);
const source = z.enum(["custom", "use_sign_in"]);
const patch = z.object({ locale: z.enum(["en", "fr"]).optional(), phoneSource: source.optional(), emailSource: source.optional(), phoneMethod: z.enum(["sms", "whatsapp", "school_default"]).optional(), phoneEnabled: z.boolean().optional(), emailEnabled: z.boolean().optional(), pushEnabled: z.boolean().optional() }).strict().openapi("UpdateBusinessPreferences");
const preferences = patch.required().extend({ locale: z.enum(["fr", "en"]).optional(), customEmail: z.string().nullable(), customPhone: z.string().nullable(), primaryEmail: z.string().nullable(), primaryPhone: z.string().nullable(), methods: z.array(method), defaultMethod: method.nullable() }).openapi("BusinessPreferences");
const start = z.object({ kind: z.enum(["email", "phone"]), value: z.string().trim().min(1).max(254), locale: z.enum(["fr", "en"]).default("fr") }).strict().openapi("StartBusinessContact");
const confirm = z.object({ challenge: z.string().uuid(), code: z.string().regex(/^\d{6}$/) }).strict().openapi("ConfirmBusinessContact");
const challenge = z.object({ challenge: z.string().uuid() }).openapi("BusinessContactChallenge");

function operation(clientKey: string, path: string, responseSchemaName: string, requestSchemaName?: string) {
  return { path: `/core/me/messaging${path}`, tags: ["Messaging preferences"], ...clientRouteOperation({ namespace: "authorization", clientKey, path: `me/messaging${path}`, requestSchemaName, responseSchemaName }) };
}
router.openapi(createRoute({ method: "get", ...operation("getBusinessPreferences", "", "BusinessPreferences"), responses: { 200: jsonContent(preferences, "My school messaging preferences"), ...coreRouteErrorResponses } }), async (c) => {
  if (!c.var.actor)
    return unauthorizedResponse(c);
  c.header("Cache-Control", "private, no-store");
  try {
    return c.json(await new BusinessPreferenceWorkflow(c.var.schoolApp.forActor(c.var.actor).baseService).read(), 200);
  }
  catch (error) { return routeErrorResponse(c, error); }
});
router.openapi(createRoute({ method: "post", ...operation("updateBusinessPreferences", "/preferences", "BusinessPreferences", "UpdateBusinessPreferences"), request: { body: jsonContent(patch, "Changed preferences") }, responses: { 200: jsonContent(preferences, "Saved preferences"), ...coreRouteErrorResponses } }), async (c) => {
  if (!c.var.actor)
    return unauthorizedResponse(c);
  try {
    return c.json(await new BusinessPreferenceWorkflow(c.var.schoolApp.forActor(c.var.actor).baseService).update(c.req.valid("json")), 200);
  }
  catch (error) { return routeErrorResponse(c, error); }
});
router.openapi(createRoute({ method: "post", ...operation("startBusinessContact", "/verify", "BusinessContactChallenge", "StartBusinessContact"), request: { body: jsonContent(start, "New contact") }, responses: { 200: jsonContent(challenge, "Verification challenge"), ...coreRouteErrorResponses } }), async (c) => {
  if (!c.var.actor)
    return unauthorizedResponse(c);
  try {
    const input = c.req.valid("json");
    const workflow = new BusinessPreferenceWorkflow(c.var.schoolApp.forActor(c.var.actor).baseService);
    return c.json(await workflow.start(input.kind, input.value, async (destination, code, id) => {
      const runtime = await c.var.apiRuntime!.getIdentityRuntime!();
      await runtime.sendContactCode(input.kind, destination, code, id, input.locale);
    }), 200);
  }
  catch (error) { return routeErrorResponse(c, error); }
});
router.openapi(createRoute({ method: "post", ...operation("confirmBusinessContact", "/confirm", "BusinessPreferences", "ConfirmBusinessContact"), request: { body: jsonContent(confirm, "Contact verification proof") }, responses: { 200: jsonContent(preferences, "Saved contact"), ...coreRouteErrorResponses } }), async (c) => {
  if (!c.var.actor)
    return unauthorizedResponse(c);
  try {
    const input = c.req.valid("json");
    return c.json(await new BusinessPreferenceWorkflow(c.var.schoolApp.forActor(c.var.actor).baseService).confirm(input.challenge, input.code), 200);
  }
  catch (error) { return routeErrorResponse(c, error); }
});
export default router;
