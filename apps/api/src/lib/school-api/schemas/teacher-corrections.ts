import { correctionProposalSchema, teacherCorrectionSchema } from "@edaya/core";
import { z } from "@hono/zod-openapi";
import { marksCorrectionResponseSchema } from "./marks-corrections";

export const teacherCorrectionResponseSchema = teacherCorrectionSchema.extend({
  createdAt: z.string().datetime(),
  decidedAt: z.string().datetime().optional(),
  revisions: z.array(teacherCorrectionSchema.shape.revisions.removeDefault().element.extend({ at: z.string().datetime() })),
  documentIssuanceId: z.string().optional(),
}).openapi("TeacherCorrectionResponse");
export const teacherWorkflowStateResponseSchema = z.object({ schoolId: z.string(), workflow: z.enum(["attendance", "report_comments", "logbook", "discipline"]), targetId: z.string(), version: z.number().int(), locked: z.boolean(), payload: z.record(z.unknown()), history: z.array(z.object({ at: z.string(), subjectId: z.string(), action: z.string(), payload: z.record(z.unknown()) })) }).openapi("TeacherWorkflowStateResponse");
export const teacherWorkflowStateListResponseSchema = z.array(teacherWorkflowStateResponseSchema).openapi("TeacherWorkflowStateListResponse");
const gradeQueueCorrectionSchema = marksCorrectionResponseSchema.extend({ workflow: z.literal("grades"), targetId: z.string(), classGroupId: z.string(), periodId: z.string(), studentIds: z.array(z.string()) });
const queueCorrectionSchema = z.union([teacherCorrectionResponseSchema, gradeQueueCorrectionSchema]);
export const teacherCorrectionDetailResponseSchema = z.object({ context: z.object({ className: z.string(), teacherName: z.string(), students: z.array(z.object({ id: z.string(), name: z.string() })) }), correction: queueCorrectionSchema, original: z.record(z.unknown()).optional(), history: teacherWorkflowStateResponseSchema.shape.history, allowedActions: z.object({ approve: z.boolean(), reject: z.boolean(), withdraw: z.boolean(), publish: z.boolean().optional() }) }).openapi("TeacherCorrectionDetailResponse");
export const teacherCorrectionsResponseSchema = z.object({ items: z.array(z.union([teacherCorrectionResponseSchema.extend({ title: z.string(), className: z.string(), teacherName: z.string(), students: z.array(z.object({ id: z.string(), name: z.string() })) }), gradeQueueCorrectionSchema.extend({ title: z.string(), className: z.string(), teacherName: z.string(), students: z.array(z.object({ id: z.string(), name: z.string() })) })])), filters: z.object({ classes: z.array(z.object({ value: z.string(), label: z.string() })), teachers: z.array(z.object({ value: z.string(), label: z.string() })), students: z.array(z.object({ value: z.string(), label: z.string() })) }), total: z.number(), offset: z.number(), limit: z.number() }).openapi("TeacherCorrectionsResponse");
export const teacherWorkflowEligibilityResponseSchema = z.object({ historicalReferences: z.array(z.object({ matterId: z.string(), notes: z.string().nullable() })).optional(), delivered: z.boolean().optional(), version: z.number(), locked: z.boolean(), official: correctionProposalSchema, context: z.object({ className: z.string(), teacherName: z.string(), students: z.array(z.object({ id: z.string(), name: z.string() })) }), history: teacherWorkflowStateResponseSchema.shape.history, corrections: z.array(teacherCorrectionResponseSchema), consequences: z.array(z.string()) }).openapi("TeacherWorkflowEligibilityResponse");
const attendanceCallShape = z.object({ key: z.string(), version: z.number(), submitted: z.boolean(), entries: z.array(z.object({ studentId: z.string(), status: z.enum(["present", "absent", "late"]), notes: z.string().nullable().optional(), teacherExplanation: z.string().nullable().optional() })), records: z.array(z.object({ departedAt: z.string().datetime().nullable().optional() }).catchall(z.unknown())), students: z.array(z.object({ id: z.string(), firstName: z.string(), lastName: z.string() })) });
export const attendanceCallResponseSchema = attendanceCallShape.openapi("AttendanceCallResponse");
/** @deprecated Use `attendanceCallResponseSchema` (same shape). */
export const teacherAttendanceCallResponseSchema = attendanceCallShape.openapi("TeacherAttendanceCallResponse");
