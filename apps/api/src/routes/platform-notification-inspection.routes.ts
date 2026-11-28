import type { AppRouteHandler } from "@/http/types";
import { createRoute } from "@hono/zod-openapi";
import * as HttpStatusCodes from "stoker/http-status-codes";
import { jsonContent } from "stoker/openapi/helpers";
import { routeErrorResponse, unauthorizedResponse } from "@/http/responses";
import { clientRouteOperation } from "@/lib/school-api/openapi/client-extensions";
import { schoolApiPath } from "@/lib/school-api/routes/paths";
import { coreRouteErrorResponses } from "@/lib/school-api/routes/shared";
import {
  getPlatformNotificationDeliveryInspectionQuerySchema,
  listPlatformNotificationDeliveriesQuerySchema,
  notificationDeliveryFilters,
  notificationDeliveryInspectionResponseSchema,
  notificationDeliveryListResponseSchema,
} from "@/lib/school-api/schemas/notification-inspection";

export const listPlatformNotificationDeliveriesRoute = createRoute({
  method: "post",
  path: schoolApiPath("platform", "notification-deliveries", "list"),
  tags: ["Core Platform"],
  summary: "List notification deliveries across schools (platform action notification_log.read; audited)",
  ...clientRouteOperation({
    namespace: "platformUsers",
    clientKey: "listNotificationDeliveries",
    path: "platform/notification-deliveries/list",
    requestSchemaName: "ListPlatformNotificationDeliveriesQuery",
    responseSchemaName: "NotificationDeliveryListResponse",
  }),
  request: {
    body: jsonContent(listPlatformNotificationDeliveriesQuerySchema, "Delivery filters"),
  },
  responses: {
    [HttpStatusCodes.OK]: jsonContent(notificationDeliveryListResponseSchema, "Deliveries with per-channel outcomes"),
    ...coreRouteErrorResponses,
  },
});

export const getPlatformNotificationDeliveryInspectionRoute = createRoute({
  method: "post",
  path: schoolApiPath("platform", "notification-deliveries", "inspect"),
  tags: ["Core Platform"],
  summary: "Inspect one notification delivery in any school (platform action notification_log.read; audited)",
  ...clientRouteOperation({
    namespace: "platformUsers",
    clientKey: "inspectNotificationDelivery",
    path: "platform/notification-deliveries/inspect",
    requestSchemaName: "GetPlatformNotificationDeliveryInspectionQuery",
    responseSchemaName: "NotificationDeliveryInspectionResponse",
  }),
  request: {
    body: jsonContent(getPlatformNotificationDeliveryInspectionQuerySchema, "Delivery to inspect"),
  },
  responses: {
    [HttpStatusCodes.OK]: jsonContent(notificationDeliveryInspectionResponseSchema, "Delivery inspection"),
    ...coreRouteErrorResponses,
  },
});

export const listPlatformNotificationDeliveriesHandler: AppRouteHandler<typeof listPlatformNotificationDeliveriesRoute> = async (c) => {
  const actor = c.get("actor");
  if (!actor || actor.kind !== "platform")
    return unauthorizedResponse(c);
  try {
    const body = c.req.valid("json");
    return c.json(await c.var.schoolApp.listPlatformNotificationDeliveries(actor, notificationDeliveryFilters(body)) as never, HttpStatusCodes.OK);
  }
  catch (err) {
    return routeErrorResponse(c, err);
  }
};

export const getPlatformNotificationDeliveryInspectionHandler: AppRouteHandler<typeof getPlatformNotificationDeliveryInspectionRoute> = async (c) => {
  const actor = c.get("actor");
  if (!actor || actor.kind !== "platform")
    return unauthorizedResponse(c);
  try {
    const body = c.req.valid("json");
    return c.json(await c.var.schoolApp.getPlatformNotificationDeliveryInspection(actor, body) as never, HttpStatusCodes.OK);
  }
  catch (err) {
    return routeErrorResponse(c, err);
  }
};
