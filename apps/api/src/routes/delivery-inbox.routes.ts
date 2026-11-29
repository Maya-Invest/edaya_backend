import { deliveryInboxPage, deliveryInboxQuery } from "@edaya/core";
import { createRoute, z } from "@hono/zod-openapi";
import { jsonContent } from "stoker/openapi/helpers";
import { queryRouteOperation } from "@/lib/school-api/openapi/client-extensions";
import { coreRouteErrorResponses } from "@/lib/school-api/routes/shared";
import { actorQueryHandler } from "@/lib/school-api/routes/actor-query-handler";

export const deliveryQuery = deliveryInboxQuery.openapi("DeliveryInboxQuery");
const deliveryResponse = deliveryInboxPage.openapi("DeliveryInboxPage");
export const unreadQuery = z.object({}).openapi("UnreadConversationCountQuery");
const unreadResponse = z.object({ count: z.number().int().nonnegative() }).openapi("UnreadConversationCount");

export const deliveryRoute = createRoute({
  method: "get",
  path: "/core/inbox/deliveries",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getDeliveryInbox", publicName: "delivery-inbox", requestSchema: deliveryQuery, responseSchema: deliveryResponse }),
  request: { query: deliveryQuery },
  responses: { 200: jsonContent(deliveryResponse, "Page of school notices and full unread notice count for the selected profile"), ...coreRouteErrorResponses },
});
export const deliveryHandler = actorQueryHandler(deliveryRoute, (service, query) => service.getDeliveryInbox(query));

export const unreadRoute = createRoute({
  method: "get",
  path: "/core/inbox/unread-conversations",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getUnreadConversationCount", publicName: "unread-conversation-count", requestSchema: unreadQuery, responseSchema: unreadResponse }),
  request: { query: unreadQuery },
  responses: { 200: jsonContent(unreadResponse, "Unread conversations for the selected profile"), ...coreRouteErrorResponses },
});
export const unreadHandler = actorQueryHandler(unreadRoute, service => service.getUnreadConversationCount());
