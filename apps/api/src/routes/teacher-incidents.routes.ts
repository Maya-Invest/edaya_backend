import { teacherIncidentDetailInput, teacherIncidentItem, teacherIncidentsInput, teacherIncidentsPage } from "@edaya/core";
import { createRoute, z } from "@hono/zod-openapi";
import { jsonContent } from "stoker/openapi/helpers";
import { queryRouteOperation } from "@/lib/school-api/openapi/client-extensions";
import { coreRouteErrorResponses } from "@/lib/school-api/routes/shared";

import { teacherWorkflowEligibilityResponseSchema } from "@/lib/school-api/schemas/teacher-corrections";
import { actorQueryHandler } from "@/lib/school-api/routes/actor-query-handler";

export const teacherIncidentsQuery = teacherIncidentsInput.openapi("TeacherIncidentsQuery");
const teacherIncidentsResponse = teacherIncidentsPage.openapi("TeacherIncidentsPage");
export const teacherIncidentsRoute = createRoute({
  method: "get",
  path: "/core/teacher/incidents",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getTeacherIncidents", publicName: "teacher-incidents", requestSchema: teacherIncidentsQuery, responseSchema: teacherIncidentsResponse }),
  request: { query: teacherIncidentsQuery },
  responses: { 200: jsonContent(teacherIncidentsResponse, "Page of incidents authored by the teacher in the selected class"), ...coreRouteErrorResponses },
});
export const teacherIncidentsHandler = actorQueryHandler(teacherIncidentsRoute, (service, query) => service.getTeacherIncidents(query));

export const teacherIncidentDetailQuery = teacherIncidentDetailInput.openapi("TeacherIncidentDetailQuery");
const teacherIncidentDetailResponse = z.object({ incident: teacherIncidentItem, eligibility: teacherWorkflowEligibilityResponseSchema }).openapi("TeacherIncidentDetail");
export const teacherIncidentDetailRoute = createRoute({
  method: "get",
  path: "/core/teacher/incidents/detail",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getTeacherIncidentDetail", publicName: "teacher-incident-detail", requestSchema: teacherIncidentDetailQuery, responseSchema: teacherIncidentDetailResponse }),
  request: { query: teacherIncidentDetailQuery },
  responses: { 200: jsonContent(teacherIncidentDetailResponse, "Selected incident and its authorized workflow state"), ...coreRouteErrorResponses },
});
export const teacherIncidentDetailHandler = actorQueryHandler(teacherIncidentDetailRoute, (service, query) => service.getTeacherIncidentDetail(query));
