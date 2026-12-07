import { assessmentResultSchema, assessmentSchema, gradeScaleRangeSchema as coreGradeScaleRangeSchema, DeadlineComplianceStatus, gradeScaleSchema, reportCardResultSchema } from '@edaya/core'
import { z } from 'zod'
import { field, objectFromSchema } from '../shared/command-schema-fields'

/** Command input schemas for this capability; the API names them for OpenAPI. */

export const configureGradingInputSchema = z.object({
  requestId: field.id(),
  gradeLevelId: field.id(),
  academicYearId: field.id(),
  expectedScaleRevision: z.number().int().nonnegative().optional(),
  scaleId: field.id(),
  expectedRevision: z.number().int().nonnegative(),
  confirmed: z.boolean(),
})

export const createAssessmentInputSchema = objectFromSchema(assessmentSchema).omit({ marksStatus: true, marksRevision: true, marksReview: true }).omit({ completedAt: true })

export const submitAssessmentMarksInputSchema = z.object({
  requestId: z.string().trim().min(1).max(200),
  assessmentId: z.string().trim().min(1),
  expectedRevision: z.number().int().nonnegative(),
})

export const completeAssessmentInputSchema = z.object({
  assessmentId: field.id(),
  completedAt: field.optionalDate(),
})

export const recordAssessmentResultInputSchema = objectFromSchema(assessmentResultSchema).omit({ revision: true, originalEntry: true, calculation: true }).extend({ requestId: z.string().trim().min(1).max(200), expectedRevision: z.number().int().nonnegative(), expectedGradingRevision: z.number().int().nonnegative().optional() }).omit({ status: true, notes: true, createdBy: true, createdAt: true })

export const recordAssessmentResultsInputSchema = z.object({ requestId: z.string().trim().min(1).max(200), assessmentId: z.string().trim().min(1), expectedRevision: z.number().int().nonnegative(), expectedGradingRevision: z.number().int().nonnegative().optional(), results: z.array(objectFromSchema(assessmentResultSchema).omit({ revision: true, originalEntry: true, calculation: true }).omit({ assessmentId: true, createdBy: true, createdAt: true })).min(1).max(500) })

export const recordAssessmentResultComplianceInputSchema = objectFromSchema(assessmentResultSchema).omit({ revision: true, originalEntry: true, calculation: true }).extend({ requestId: z.string().trim().min(1).max(200), expectedRevision: z.number().int().nonnegative() }).omit({ score: true, designation: true, createdBy: true, createdAt: true }).extend({
  status: z.nativeEnum(DeadlineComplianceStatus),
})

export const generateReportCardResultInputSchema = objectFromSchema(reportCardResultSchema)
  .omit({
    gradeLevelId: true,
    academicYearId: true,
    reportConfigurationRevision: true,
    grading: true,
    gradingPolicyRevision: true,
    revisedDraft: true,
    publicationHistory: true,
    version: true,
    sourceAssessments: true,
    sourceMarks: true,
    pendingCorrectionIds: true,
    pendingAssessmentIds: true,
    calculationStale: true,
    classGroupId: true,
    periodId: true,
    sectionResults: true,
    attendanceSummary: true,
    assessmentResultCount: true,
    overallAverage: true,
    rank: true,
    classSize: true,
    passThreshold: true,
    teacherComment: true,
    principalComment: true,
    status: true,
    publishedAt: true,
  })
  .extend({
    periodId: field.id(),
  })

export const writeHomeroomReportCommentInputSchema = z.object({
  requestId: z.string().trim().min(1).max(200),
  expectedVersion: z.number().int().nonnegative(),
  id: field.id(),
  teacherComment: field.text(),
})

export const writeReportCardSectionCommentsInputSchema = z.object({
  requestId: z.string().trim().min(1).max(200),
  expectedVersion: z.number().int().nonnegative(),
  id: field.id(),
  sections: z.array(z.object({
    sectionId: field.id(),
    comment: field.nullableText(),
  })).min(1),
})

export const publishReportCardResultInputSchema = z.object({
  reviewedReportConfigurationRevision: z.number().int().nonnegative(),
  reviewedGradingRevision: z.number().int().positive().optional(),
  reviewedDraftVersion: z.number().int().positive().optional(),
  id: field.id(),
  studentId: field.id(),
  periodId: field.id(),
  publishedAt: field.optionalDate(),
})

export const listClassSubjectAssessmentResultsForPeriodInputSchema = z.object({
  classSubjectId: field.id(),
  periodId: field.id(),
})

export const configureGradeScaleInputSchema = z.object({
  requestId: field.id(),
  id: field.id(),
  expectedRevision: z.number().int().nonnegative(),
  action: z.enum(['metadata', 'interval', 'remove-interval', 'convert', 'delete']),
  metadata: objectFromSchema(gradeScaleSchema).pick({ name: true, shortName: true, minScore: true, maxScore: true, decimalPlaces: true, roundingMode: true, description: true }).optional(),
  interval: coreGradeScaleRangeSchema.omit({ maxScore: true }).extend({ id: field.id() }).optional(),
  intervalId: field.id().optional(),
})
