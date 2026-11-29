import { createRoute, z } from "@hono/zod-openapi";
import { jsonContent } from "stoker/openapi/helpers";
import { queryRouteOperation } from "@/lib/school-api/openapi/client-extensions";
import { coreRouteErrorResponses } from "@/lib/school-api/routes/shared";
import { actorQueryHandler } from "@/lib/school-api/routes/actor-query-handler";

export const conversationCountQuery = z.object({}).openapi("UnresolvedConversationCountQuery");
const responseSchema = z.object({ count: z.number().int().nonnegative() }).openapi("UnresolvedConversationCount");
export const conversationCountRoute = createRoute({
  method: "get",
  path: "/core/inbox/unresolved-count",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getUnresolvedConversationCount", publicName: "unresolved-conversation-count", requestSchema: conversationCountQuery, responseSchema }),
  request: { query: conversationCountQuery },
  responses: { 200: jsonContent(responseSchema, "Unresolved conversations visible to this profile"), ...coreRouteErrorResponses },
});

export const conversationCountHandler = actorQueryHandler(conversationCountRoute, service => service.getUnresolvedConversationCount());
