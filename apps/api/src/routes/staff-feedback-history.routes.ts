import { staffFeedbackHistoryExport, staffFeedbackHistoryFilter, staffFeedbackHistoryInput, staffFeedbackHistoryPage } from "@edaya/core";
import { createRoute } from "@hono/zod-openapi";
import { jsonContent } from "stoker/openapi/helpers";
import { queryRouteOperation } from "@/lib/school-api/openapi/client-extensions";
import { coreRouteErrorResponses } from "@/lib/school-api/routes/shared";
import { actorQueryHandler } from "@/lib/school-api/routes/actor-query-handler";

export const historyQuery = staffFeedbackHistoryInput.openapi("StaffFeedbackHistoryQuery");
const historyResponse = staffFeedbackHistoryPage.openapi("StaffFeedbackHistoryResponse");
export const historyRoute = createRoute({
  method: "get",
  path: "/core/staff/feedback/history",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getStaffFeedbackHistory", publicName: "staff-feedback-history", requestSchema: historyQuery, responseSchema: historyResponse }),
  request: { query: historyQuery },
  responses: { 200: jsonContent(historyResponse, "A page of matching campaigns and the complete filtered count"), ...coreRouteErrorResponses },
});
export const historyHandler = actorQueryHandler(historyRoute, (service, query) => service.getStaffFeedbackHistory(query));

export const historyExportQuery = staffFeedbackHistoryFilter.openapi("StaffFeedbackHistoryExportQuery");
const historyExportResponse = staffFeedbackHistoryExport.openapi("StaffFeedbackHistoryExportResponse");
export const historyExportRoute = createRoute({
  method: "get",
  path: "/core/staff/feedback/history/export",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getStaffFeedbackHistoryExport", publicName: "staff-feedback-history-export", requestSchema: historyExportQuery, responseSchema: historyExportResponse }),
  request: { query: historyExportQuery },
  responses: { 200: jsonContent(historyExportResponse, "All matching campaign summaries for export"), ...coreRouteErrorResponses },
});
export const historyExportHandler = actorQueryHandler(historyExportRoute, (service, query) => service.getStaffFeedbackHistoryExport(query));
