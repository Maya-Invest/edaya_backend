import { teacherLogbookInput, teacherLogbookPage } from "@edaya/core";
import { createRoute } from "@hono/zod-openapi";
import { jsonContent } from "stoker/openapi/helpers";
import { queryRouteOperation } from "@/lib/school-api/openapi/client-extensions";
import { actorQueryHandler } from "@/lib/school-api/routes/actor-query-handler";
import { coreRouteErrorResponses } from "@/lib/school-api/routes/shared";

export const logbookQuery = teacherLogbookInput.openapi("TeacherLogbookQuery");
const response = teacherLogbookPage.openapi("TeacherLogbookPage");
export const teacherLogbookRoute = createRoute({
  method: "get",
  path: "/core/teacher/logbook",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getTeacherLogbook", publicName: "teacher-logbook", requestSchema: logbookQuery, responseSchema: response }),
  request: { query: logbookQuery },
  responses: { 200: jsonContent(response, "Page of lessons for the teacher's selected offering"), ...coreRouteErrorResponses },
});
export const teacherLogbookHandler = actorQueryHandler(teacherLogbookRoute, (service, query) => service.getTeacherLogbook(query));
