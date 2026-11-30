import { z } from 'zod'
import { field } from '../shared/command-schema-fields'
import { familyFeedbackAnswerInputSchema, optionalCommandText } from '../shared/command-schemas'

/** Command input schemas for this capability; the API names them for OpenAPI. */

export const familyFeedbackAnswersInputSchema = z.record(
  z.string().trim().min(1),
  familyFeedbackAnswerInputSchema,
)

export const familyFeedbackTemplateQuestionInputSchema = z.object({
  id: z.string().trim().min(1).max(80),
  label: z.string().trim().min(1).max(500),
  description: optionalCommandText(),
  order: z.number().int().nonnegative(),
})

export const createFamilyFeedbackTemplateInputSchema = z.object({
  requestId: field.id(),
  id: field.id().optional(),
  title: z.string().trim().min(1).max(200),
  description: optionalCommandText(),
  questions: z.array(familyFeedbackTemplateQuestionInputSchema).min(1).max(20),
  allowComment: z.boolean().optional(),
  isDefault: z.boolean().optional(),
})

export const updateFamilyFeedbackTemplateInputSchema = z.object({
  requestId: field.id(),
  id: field.id(),
  title: z.string().trim().min(1).max(200).optional(),
  description: z.string().trim().max(1000).nullable().optional(),
  questions: z.array(familyFeedbackTemplateQuestionInputSchema).min(1).max(20).optional(),
  allowComment: z.boolean().optional(),
  isDefault: z.boolean().optional(),
})

export const archiveFamilyFeedbackTemplateInputSchema = z.object({
  requestId: field.id(),
  id: field.id(),
})

export const createFamilyFeedbackCampaignInputSchema = z.object({
  requestId: field.id(),
  id: field.id().optional(),
  title: z.string().trim().min(1).max(200),
  academicYearId: field.id(),
  academicPeriodId: field.id().optional(),
  templateId: field.id(),
  classGroupIds: z.array(field.id()).min(1),
  opensAt: field.optionalDate(),
  closesAt: field.optionalDate(),
})

export const updateFamilyFeedbackCampaignInputSchema = z.object({
  requestId: field.id(),
  id: field.id(),
  title: z.string().trim().min(1).max(200).optional(),
  academicPeriodId: field.id().nullable().optional(),
  templateId: field.id().optional(),
  classGroupIds: z.array(field.id()).min(1).optional(),
  opensAt: field.nullableDate(),
  closesAt: field.nullableDate(),
})

export const familyFeedbackCampaignIdInputSchema = z.object({
  requestId: field.id(),
  id: field.id(),
})

export const submitFamilyFeedbackResponseInputSchema = z.object({
  requestId: field.id(),
  campaignId: field.id(),
  targetId: field.id(),
  studentId: field.id(),
  answers: familyFeedbackAnswersInputSchema,
  comment: field.optionalString(),
})

export const saveFamilyFeedbackThemeDraftInputSchema = z.object({
  requestId: field.id(),
  campaignId: field.id(),
  targetId: field.id(),
  themeDraft: field.text(),
})
