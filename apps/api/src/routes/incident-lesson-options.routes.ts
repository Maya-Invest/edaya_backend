import { incidentLessonOptionsInput, incidentLessonOptionsPage } from "@edaya/core";
import { createRoute } from "@hono/zod-openapi";
import { jsonContent } from "stoker/openapi/helpers";
import { queryRouteOperation } from "@/lib/school-api/openapi/client-extensions";
import { coreRouteErrorResponses } from "@/lib/school-api/routes/shared";
import { actorQueryHandler } from "@/lib/school-api/routes/actor-query-handler";

export const incidentLessonOptionsQuery = incidentLessonOptionsInput.openapi("IncidentLessonOptionsQuery");
const incidentLessonOptionsResponse = incidentLessonOptionsPage.openapi("IncidentLessonOptionsResponse");
export const incidentLessonOptionsRoute = createRoute({
  method: "get",
  path: "/core/staff/incidents/lesson-options",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getIncidentLessonOptions", publicName: "incident-lesson-options", requestSchema: incidentLessonOptionsQuery, responseSchema: incidentLessonOptionsResponse }),
  request: { query: incidentLessonOptionsQuery },
  responses: { 200: jsonContent(incidentLessonOptionsResponse, "A page of visible lesson options and the selected lesson"), ...coreRouteErrorResponses },
});
export const incidentLessonOptionsHandler = actorQueryHandler(incidentLessonOptionsRoute, (service, query) => service.getIncidentLessonOptions(query));
