import { classReportRosterInput, classReportRosterPage } from "@edaya/core";
import { createRoute } from "@hono/zod-openapi";
import { jsonContent } from "stoker/openapi/helpers";
import { queryRouteOperation } from "@/lib/school-api/openapi/client-extensions";
import { coreRouteErrorResponses } from "@/lib/school-api/routes/shared";
import { actorQueryHandler } from "@/lib/school-api/routes/actor-query-handler";

export const classReportRosterQuery = classReportRosterInput.openapi("ClassReportRosterQuery");
const classReportRosterResponse = classReportRosterPage.openapi("ClassReportRosterResponse");
export const classReportRosterRoute = createRoute({
  method: "get",
  path: "/core/reports/class-roster",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getClassReportRoster", publicName: "class-report-roster", requestSchema: classReportRosterQuery, responseSchema: classReportRosterResponse }),
  request: { query: classReportRosterQuery },
  responses: { 200: jsonContent(classReportRosterResponse, "Authorized class pupils and full-period report totals"), ...coreRouteErrorResponses },
});
export const classReportRosterHandler = actorQueryHandler(classReportRosterRoute, (service, query) => service.getClassReportRoster(query));
