import { FamilyFeedbackCampaignStatus, staffFeedbackOptionsInput, staffFeedbackOptionsPage, teacherFeedbackSelection, teacherFeedbackSummary } from "@edaya/core";
import { createRoute, z } from "@hono/zod-openapi";
import { jsonContent } from "stoker/openapi/helpers";
import { queryRouteOperation } from "@/lib/school-api/openapi/client-extensions";
import { coreRouteErrorResponses } from "@/lib/school-api/routes/shared";
import { actorQueryHandler } from "@/lib/school-api/routes/actor-query-handler";
import {
  familyFeedbackCampaignProjectionQueryResponseSchema,
  guardianFamilyFeedbackCampaignListResponseSchema,
  staffFeedbackTeacherTargetSchema,
} from "@/lib/school-api/schemas/queries";

export const guardianFeedbackQuery = z.object({
  studentId: z.string().min(1).optional(),
}).openapi("GuardianFeedbackCampaignsQuery");
const guardianResponse = z.object({ items: guardianFamilyFeedbackCampaignListResponseSchema }).openapi("GuardianFeedbackCampaignsPage");
export const guardianFeedbackRoute = createRoute({
  method: "get",
  path: "/core/guardian/feedback/campaigns",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getGuardianFeedbackCampaigns", publicName: "guardian-feedback-campaigns", requestSchema: guardianFeedbackQuery, responseSchema: guardianResponse }),
  request: { query: guardianFeedbackQuery },
  responses: { 200: jsonContent(guardianResponse, "Campaigns with per-target progress visible for this guardian"), ...coreRouteErrorResponses },
});
export const guardianFeedbackHandler = actorQueryHandler(guardianFeedbackRoute, async (service, query) => ({ items: await service.listGuardianFamilyFeedbackCampaigns(query) }));

export const teacherFeedbackQuery = teacherFeedbackSelection.openapi("TeacherFeedbackSummariesQuery");
const teacherResponse = z.object({ items: z.array(teacherFeedbackSummary) }).openapi("TeacherFeedbackSummaries");
export const teacherFeedbackRoute = createRoute({
  method: "get",
  path: "/core/teacher/feedback/summaries",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getTeacherFeedbackSummaries", publicName: "teacher-feedback-summaries", requestSchema: teacherFeedbackQuery, responseSchema: teacherResponse }),
  request: { query: teacherFeedbackQuery },
  responses: { 200: jsonContent(teacherResponse, "Published feedback summaries visible to this teacher"), ...coreRouteErrorResponses },
});
export const teacherFeedbackHandler = actorQueryHandler(teacherFeedbackRoute, async (service, query) => ({ items: await service.getTeacherFeedbackSummaries(query) }));

export const staffFeedbackQuery = z.object({
  academicYearId: z.string().min(1).optional(),
  campaignId: z.string().min(1).optional(),
  status: z.nativeEnum(FamilyFeedbackCampaignStatus).optional(),
  teacherId: z.string().min(1).optional(),
}).openapi("StaffFeedbackCampaignsQuery");
const staffResponse = z.object({
  items: z.array(familyFeedbackCampaignProjectionQueryResponseSchema),
}).openapi("StaffFeedbackCampaigns");
export const staffFeedbackRoute = createRoute({
  method: "get",
  path: "/core/staff/feedback/campaigns",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getStaffFeedbackCampaigns", publicName: "staff-feedback-campaigns", requestSchema: staffFeedbackQuery, responseSchema: staffResponse }),
  request: { query: staffFeedbackQuery },
  responses: { 200: jsonContent(staffResponse, "Staff campaigns with class, target, and slot summaries"), ...coreRouteErrorResponses },
});
export const staffFeedbackHandler = actorQueryHandler(staffFeedbackRoute, async (service, query) => ({ items: await service.getStaffFeedbackCampaigns(query) }));

export const staffOptionsQuery = staffFeedbackOptionsInput.openapi("StaffFeedbackOptionsQuery");
const optionsResponse = staffFeedbackOptionsPage.openapi("StaffFeedbackOptionsPage");
export const staffOptionsRoute = createRoute({
  method: "get",
  path: "/core/staff/feedback/options",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getStaffFeedbackOptions", publicName: "staff-feedback-options", requestSchema: staffOptionsQuery, responseSchema: optionsResponse }),
  request: { query: staffOptionsQuery },
  responses: { 200: jsonContent(optionsResponse, "Active feedback templates and class groups for campaign setup"), ...coreRouteErrorResponses },
});
export const staffOptionsHandler = actorQueryHandler(staffOptionsRoute, (service, query) => service.getStaffFeedbackOptions(query));

export const staffTeacherTargetsQuery = z.object({
  teacherId: z.string().min(1),
  academicYearId: z.string().min(1).optional(),
}).openapi("StaffFeedbackTeacherTargetsQuery");
const staffTeacherTargetsResponse = z.object({
  items: z.array(staffFeedbackTeacherTargetSchema),
}).openapi("StaffFeedbackTeacherTargets");
export const staffTeacherTargetsRoute = createRoute({
  method: "get",
  path: "/core/staff/feedback/teacher-targets",
  tags: ["Core Queries"],
  ...queryRouteOperation({ methodName: "getStaffFeedbackTeacherTargets", publicName: "staff-feedback-teacher-targets", requestSchema: staffTeacherTargetsQuery, responseSchema: staffTeacherTargetsResponse }),
  request: { query: staffTeacherTargetsQuery },
  responses: { 200: jsonContent(staffTeacherTargetsResponse, "Feedback targets associated with a specific teacher"), ...coreRouteErrorResponses },
});
export const staffTeacherTargetsHandler = actorQueryHandler(staffTeacherTargetsRoute, async (service, query) => ({ items: await service.getStaffFeedbackTeacherTargets(query) }));
