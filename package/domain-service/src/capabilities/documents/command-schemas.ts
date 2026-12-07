import { attachmentSchema, DOCUMENT_TEMPLATE_KEYS, SCHOOL_ISSUANCE_ASSET_PURPOSES } from '@edaya/core'
import { z } from 'zod'
import { field, objectFromSchema } from '../shared/command-schema-fields'

/** Command input schemas for this capability; the API names them for OpenAPI. */

export const renderClassLogbookInputSchema = z.object({
  classGroupId: field.id(),
  academicPeriodId: field.id().optional(),
  classSubjectId: field.id().optional(),
  locale: z.enum(['fr', 'en']).optional(),
  requestId: field.id().optional(),
})

export const documentStaffFieldsSchema = z.object({
  recipient: z.string().min(1).optional(),
  date: z.string().min(1).optional(),
  location: z.string().min(1).optional(),
  reason: z.string().min(1).optional(),
}).optional()

export const requestDocumentIssuanceInputSchema = z.object({
  id: field.id().optional(),
  requestId: field.id(),
  templateKey: z.enum(DOCUMENT_TEMPLATE_KEYS),
  sourceId: field.id(),
  locale: z.enum(['fr', 'en']).optional(),
  academicYearId: field.id().optional(),
  academicPeriodId: field.id().optional(),
  classSubjectId: field.id().optional(),
  studentId: field.id().optional(),
  classGroupId: field.id().optional(),
  teacherId: field.id().optional(),
  staffFields: documentStaffFieldsSchema,
})

export const requestDocumentIssuanceBatchInputSchema = z.object({
  requestId: field.id(),
  templateKey: z.enum(DOCUMENT_TEMPLATE_KEYS),
  locale: z.enum(['fr', 'en']).optional(),
  academicYearId: field.id().optional(),
  items: z.array(z.object({
    sourceId: field.id(),
    requestId: field.id(),
    studentId: field.id().optional(),
    classGroupId: field.id().optional(),
    teacherId: field.id().optional(),
    academicPeriodId: field.id().optional(),
    classSubjectId: field.id().optional(),
    staffFields: documentStaffFieldsSchema,
  })).min(1).max(50),
})

export const retryDocumentIssuanceInputSchema = z.object({
  requestId: field.id(),
  issuanceId: field.id(),
})

export const voidDocumentIssuanceInputSchema = z.object({
  requestId: field.id(),
  issuanceId: field.id(),
  reason: field.text(),
})

export const createSchoolIssuanceAssetUploadInputSchema = z.object({
  purpose: z.enum(SCHOOL_ISSUANCE_ASSET_PURPOSES),
  fileName: field.string(),
  mimeType: field.string(),
  sizeBytes: field.positiveNumber(),
  attachmentId: field.id().optional(),
})

export const completeSchoolIssuanceAssetUploadInputSchema = objectFromSchema(attachmentSchema)
  .extend({ purpose: z.enum(SCHOOL_ISSUANCE_ASSET_PURPOSES) })
  .omit({ uploadedById: true })

export const clearSchoolIssuanceAssetInputSchema = z.object({
  purpose: z.enum(SCHOOL_ISSUANCE_ASSET_PURPOSES),
})

export const createTeacherSignatureUploadInputSchema = z.object({
  attachmentId: z.string().trim().min(1).optional(),
  fileName: z.string().trim().min(1),
  mimeType: z.literal('image/png'),
  sizeBytes: z.number().int().positive().max(1_048_576),
}).strict()

export const completeTeacherSignatureUploadInputSchema = z.object({ attachmentId: z.string().trim().min(1) }).strict()

export const clearTeacherSignatureInputSchema = z.object({ requestId: z.string().trim().min(1), attachmentId: z.string().trim().min(1) }).strict()
