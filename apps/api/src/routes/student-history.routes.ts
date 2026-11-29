import { studentAttendanceHistoryInput, studentAttendanceHistoryPage, studentGradeHistoryInput, studentGradeHistoryPage } from "@edaya/core";
import { createRoute } from "@hono/zod-openapi";
import { jsonContent } from "stoker/openapi/helpers";
import { queryRouteOperation } from "@/lib/school-api/openapi/client-extensions";
import { coreRouteErrorResponses } from "@/lib/school-api/routes/shared";
import { actorQueryHandler } from "@/lib/school-api/routes/actor-query-handler";

export const gradeQuery = studentGradeHistoryInput.openapi("StudentGradeHistoryQuery");
const gradeResponse = studentGradeHistoryPage.openapi("StudentGradeHistoryPage");
export const gradeRoute = createRoute({
  method: "get",
  path: "/core/students/history/grades",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getStudentGradeHistory", publicName: "student-grade-history", requestSchema: gradeQuery, responseSchema: gradeResponse }),
  request: { query: gradeQuery },
  responses: { 200: jsonContent(gradeResponse, "Authorized student grade history page and complete totals"), ...coreRouteErrorResponses },
});
export const gradeHandler = actorQueryHandler(gradeRoute, (service, query) => service.getStudentGradeHistory(query));

export const attendanceQuery = studentAttendanceHistoryInput.openapi("StudentAttendanceHistoryQuery");
const attendanceResponse = studentAttendanceHistoryPage.openapi("StudentAttendanceHistoryPage");
export const attendanceRoute = createRoute({
  method: "get",
  path: "/core/students/history/attendance",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getStudentAttendanceHistory", publicName: "student-attendance-history", requestSchema: attendanceQuery, responseSchema: attendanceResponse }),
  request: { query: attendanceQuery },
  responses: { 200: jsonContent(attendanceResponse, "Authorized student attendance history page and complete totals"), ...coreRouteErrorResponses },
});
export const attendanceHandler = actorQueryHandler(attendanceRoute, (service, query) => service.getStudentAttendanceHistory(query));
