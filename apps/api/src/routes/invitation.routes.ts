import { clientRouteOperation, queryRouteOperation } from "@/lib/school-api/openapi/client-extensions";
import { admitIdentityOnlyEntry } from "@/lib/school-api/identity-only-entry";
import { routeErrorResponse, unauthorizedResponse } from "@/http/responses";
import type { AppRouteHandler } from "@/http/types";
import { serializeCommandResult } from "@/lib/school-api/dispatch/commands";
import { coreRouteErrorResponses } from "@/lib/school-api/routes/shared";
import { AccountInvitationKind, AccountInvitationStatus } from "@edaya/core";
import { resolveInviteeDisplayName } from "@edaya/service";
import type { AccountInvitation } from "@edaya/core";
import type { SchoolRepositories } from "@edaya/service";
import { createRoute, z } from "@hono/zod-openapi";
import * as HttpStatusCodes from "stoker/http-status-codes";
import { jsonContent } from "stoker/openapi/helpers";
import { createMessageObjectSchema } from "stoker/openapi/schemas";

const phoneOptionsInput = z.object({ destination: z.string().max(32).optional() }).openapi("InvitationPhoneOptionsQuery");
const phoneOptionsResponse = z.object({ email: z.boolean(), methods: z.array(z.enum(["sms", "whatsapp"])) }).openapi("InvitationPhoneOptions");
export const invitationPhoneOptionsRoute = createRoute({
  method: "post",
  path: "/core/queries/get-invitation-phone-options",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getInvitationPhoneOptions", publicName: "get-invitation-phone-options", requestSchema: phoneOptionsInput, responseSchema: phoneOptionsResponse }),
  request: { body: jsonContent(phoneOptionsInput, "Invitation destination") },
  responses: { 200: jsonContent(phoneOptionsResponse, "Available phone delivery methods, default first"), ...coreRouteErrorResponses },
});
export const invitationPhoneOptionsHandler: AppRouteHandler<typeof invitationPhoneOptionsRoute> = async (c) => {
  const actor = c.var.actor;
  if (!actor)
    return unauthorizedResponse(c);
  try {
    const { destination } = c.req.valid("json");
    const school = c.var.schoolApp.forActor(actor);
    return c.json({ email: school.baseService.invitationDelivery.emailEnabled !== false, methods: await school.accountInvitationWorkflow.invitationPhoneOptions(destination?.replace(/[ ().-]/g, "")) }, 200);
  }
  catch (error) { return routeErrorResponse(c, error); }
};

const policyMethods = z.object({ business: z.array(z.enum(["sms", "whatsapp"])), invitation: z.array(z.enum(["sms", "whatsapp"])) }).openapi("SchoolMessagingMethods");
const policyQuery = z.object({}).strict().openapi("SchoolMessagingMethodsQuery");
export const schoolMessagingMethodsRoute = createRoute({
  method: "post",
  path: "/core/queries/get-school-messaging-methods",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getSchoolMessagingMethods", publicName: "get-school-messaging-methods", requestSchema: policyQuery, responseSchema: policyMethods }),
  request: { body: jsonContent(policyQuery, "School scope") },
  responses: { 200: jsonContent(policyMethods, "Enabled delivery methods by purpose"), ...coreRouteErrorResponses },
});
export const schoolMessagingMethodsHandler: AppRouteHandler<typeof schoolMessagingMethodsRoute> = async (c) => {
  if (!c.var.actor)
    return unauthorizedResponse(c);
  try {
    const base = c.var.schoolApp.forActor(c.var.actor).baseService;
    await base.access.school.assertManageLifecycle();
    return c.json({ business: [...base.notificationGateway.phoneMethods?.() ?? []], invitation: [...base.invitationDelivery.phoneMethods?.() ?? []] }, 200);
  }
  catch (error) { return routeErrorResponse(c, error); }
};

const sessionInvitationSchema = z.object({
  id: z.string(),
  kind: z.literal(AccountInvitationKind.Guardian),
  status: z.nativeEnum(AccountInvitationStatus),
  expiresAt: z.coerce.date(),
  schoolName: z.string(),
  inviteeName: z.string(),
  contactChannel: z.string(),
}).openapi("SessionInvitation");

const listMyInvitationsResponseSchema = z.object({
  invitations: z.array(sessionInvitationSchema),
}).openapi("ListMyInvitationsResponse");

const acceptInvitationResponseSchema = z.object({
  kind: z.literal(AccountInvitationKind.Guardian),
  entity: z.record(z.unknown()),
}).openapi("AcceptInvitationResponse");

export const listMyInvitationsRoute = createRoute({
  method: "get",
  path: "/public/me/invitations",
  tags: ["Public Invitations"],
  summary: "List pending guardian invitations for the signed-in identity",
  ...clientRouteOperation({
    namespace: "public",
    clientKey: "listMyInvitations",
    path: "public/me/invitations",
    basePath: "root",
    responseSchemaName: "ListMyInvitationsResponse",
  }),
  responses: {
    [HttpStatusCodes.OK]: jsonContent(listMyInvitationsResponseSchema, "Pending invitations for this identity"),
    ...coreRouteErrorResponses,
  },
});

export const acceptMyInvitationRoute = createRoute({
  method: "post",
  path: "/public/me/invitations/{invitationId}/accept",
  tags: ["Public Invitations"],
  summary: "Accept a pending guardian invitation for the signed-in identity",
  ...clientRouteOperation({
    namespace: "public",
    clientKey: "acceptMyInvitation",
    path: "public/me/invitations/{invitationId}/accept",
    pathParams: ["invitationId"],
    basePath: "root",
    responseSchemaName: "AcceptInvitationResponse",
  }),
  request: {
    params: z.object({
      invitationId: z.string().min(1),
    }),
  },
  responses: {
    [HttpStatusCodes.OK]: jsonContent(acceptInvitationResponseSchema, "Linked actor"),
    [HttpStatusCodes.NOT_FOUND]: jsonContent(createMessageObjectSchema(), "Invitation not found"),
    ...coreRouteErrorResponses,
  },
});

async function toSessionInvitation(
  repositories: SchoolRepositories,
  invitation: AccountInvitation,
): Promise<z.infer<typeof sessionInvitationSchema>> {
  const school = await repositories.schools.findById(invitation.schoolId);
  const guardian = await repositories.guardians.findById(invitation.targetId);
  const inviteeName = guardian ? resolveInviteeDisplayName(guardian) : "Guardian";
  return {
    id: invitation.id,
    kind: AccountInvitationKind.Guardian,
    status: invitation.status,
    expiresAt: invitation.expiresAt,
    schoolName: school?.name ?? "School",
    inviteeName,
    contactChannel: invitation.contactChannel,
  };
}

export const listMyInvitationsHandler: AppRouteHandler<typeof listMyInvitationsRoute> = async (c) => {
  const entry = await admitIdentityOnlyEntry({
    headers: c.req.raw.headers,
    identityClient: c.var.identityClient,
    schoolApp: c.var.schoolApp,
    selectedActor: c.var.actor,
  });
  if (!entry) {
    return unauthorizedResponse(c);
  }

  const invitations = await entry.listMyInvitations();
  const repositories = c.var.schoolApp.repositories;
  return c.json({
    invitations: await Promise.all(invitations.map(invitation => toSessionInvitation(repositories, invitation))),
  }, HttpStatusCodes.OK);
};

export const acceptMyInvitationHandler: AppRouteHandler<typeof acceptMyInvitationRoute> = async (c) => {
  const entry = await admitIdentityOnlyEntry({
    headers: c.req.raw.headers,
    identityClient: c.var.identityClient,
    schoolApp: c.var.schoolApp,
    selectedActor: c.var.actor,
  });
  if (!entry) {
    return unauthorizedResponse(c);
  }

  try {
    const result = await entry.acceptInvitationById(c.req.valid("param").invitationId);
    if (!result) {
      return c.json({ message: "Invitation not found" }, HttpStatusCodes.NOT_FOUND);
    }
    return c.json(
      serializeCommandResult(result) as z.infer<typeof acceptInvitationResponseSchema>,
      HttpStatusCodes.OK,
    );
  }
  catch (err) {
    return routeErrorResponse(c, err);
  }
};
