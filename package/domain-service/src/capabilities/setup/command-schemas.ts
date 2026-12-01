import { academicPeriodSchema, academicYearSchema, attachmentPurposeSchema, attachmentSchema, classGroupSchema, gradeLevelSchema, periodDefinitionSchema, resourceAssignmentSchema, resourceSchema, SCHOOL_PUBLIC_BRANDING_PURPOSES, schoolSchema, staffAssignmentSchema, staffMemberSchema, teacherSchema } from '@edaya/core'
import { z } from 'zod'
import { field, objectFromSchema } from '../shared/command-schema-fields'
import { humanCreationFields } from '../shared/command-schemas'

/** Command input schemas for this capability; the API names them for OpenAPI. */

export const gradeLevelConfigInputSchema = objectFromSchema(gradeLevelSchema).omit({ gradingPolicies: true, reportSettings: true })

export const periodDefinitionConfigInputSchema = objectFromSchema(periodDefinitionSchema)
  .omit({ schoolId: true })

export const resourceConfigInputSchema = objectFromSchema(resourceSchema)
  .omit({ schoolId: true })

export const registerSchoolInputSchema = objectFromSchema(schoolSchema)
  .extend({
    country: z.string().nullable().optional(),
    city: z.string().nullable().optional(),
  })

export const updateSchoolConfigurationInputSchema = objectFromSchema(schoolSchema)
  .partial()
  .omit({
    id: true,
    createdAt: true,
    logoAttachmentId: true,
    crestAttachmentId: true,
    stampAttachmentId: true,
    signatureAttachmentId: true,
    issuanceAssetVersion: true,
  })
  .extend({
    schoolId: field.id(),
    enforceScheduleConflicts: z.boolean().optional(),
    timetableEnforceWorkloadFulfillment: z.boolean().optional(),
    timetableExcludeBreakSlots: z.boolean().optional(),
    timetableMinDayGapSameSubject: z.number().int().nonnegative().optional(),
    timetablePreferredPeriodDefinitionIds: z.array(field.id()).optional(),
    timetableAllowUnassignedTeacherPlacements: z.boolean().optional(),
    timetableUseHomeroomTeacherFallback: z.boolean().optional(),
    timetableGenerationMode: z.enum(['weekly', 'free']).optional(),
    timetableMinPeriodSpan: z.number().int().positive().optional(),
    timetableMaxPeriodSpan: z.number().int().positive().optional(),
    country: z.string().nullable().optional(),
    city: z.string().nullable().optional(),
    postalAddress: z.string().nullable().optional(),
    phone: z.string().nullable().optional(),
    email: z.string().nullable().optional(),
    schoolCode: z.string().nullable().optional(),
    issuingName: z.string().nullable().optional(),
    publicBrandingPurposes: z.array(z.enum(SCHOOL_PUBLIC_BRANDING_PURPOSES)).optional(),
  })

export const createAcademicYearInputSchema = objectFromSchema(academicYearSchema)
  .omit({ status: true, createdAt: true })

export const publishAcademicYearInputSchema = z.object({
  academicYearId: field.id(),
})

export const archiveAcademicYearInputSchema = z.object({
  academicYearId: field.id(),
})

export const publishAcademicPeriodInputSchema = z.object({
  academicPeriodId: field.id(),
})

export const createAcademicPeriodInputSchema = objectFromSchema(academicPeriodSchema)

export const createClassGroupInputSchema = objectFromSchema(classGroupSchema)

export const updateClassGroupConfigurationInputSchema = objectFromSchema(classGroupSchema)
  .partial()
  .omit({ id: true, schoolId: true, academicYearId: true, gradeLevelId: true, createdAt: true })
  .extend({
    classGroupId: field.id(),
  })

export const registerStaffMemberInputSchema = objectFromSchema(staffMemberSchema).extend(humanCreationFields).extend({
  sendAccountInvitation: field.optionalBoolean(),
})

export const registerTeacherInputSchema = objectFromSchema(teacherSchema).extend(humanCreationFields)

export const updateStaffMemberStatusInputSchema = z.object({
  staffId: field.id(),
  isActive: field.boolean(),
})

export const updateTeacherSelfProfileInputSchema = z.object({
  firstName: field.text(),
  lastName: field.text(),
  email: field.nullableText(),
  phone: field.nullableText(),
})

export const updateStaffMemberProfileInputSchema = objectFromSchema(staffMemberSchema)
  .partial()
  .omit({
    id: true,
    schoolId: true,
    isActive: true,
    createdAt: true,
    subjectId: true,
    accountKind: true,
    serviceId: true,
    createdBySubjectId: true,
    serviceElevated: true,
    notificationEmail: true,
    notificationPhone: true,
  })
  .extend({
    staffId: field.id(),
  })

export const assignStaffToClassInputSchema = objectFromSchema(staffAssignmentSchema)
  .omit({ classSubjectId: true, lessonSessionId: true, assessmentId: true })
  .extend({
    classGroupId: field.id(),
  })

export const assignStaffToClassSubjectInputSchema = objectFromSchema(staffAssignmentSchema)
  .omit({ classGroupId: true, lessonSessionId: true, assessmentId: true })
  .extend({
    classSubjectId: field.id(),
  })

export const assignStaffToLessonSessionInputSchema = objectFromSchema(staffAssignmentSchema)
  .omit({ classGroupId: true, classSubjectId: true, assessmentId: true })
  .extend({
    lessonSessionId: field.id(),
  })

export const assignResourceToClassInputSchema = objectFromSchema(resourceAssignmentSchema)
  .omit({ lessonSessionId: true, assessmentId: true })
  .extend({
    classGroupId: field.id(),
  })

export const assignResourceToLessonSessionInputSchema = objectFromSchema(resourceAssignmentSchema)
  .omit({ classGroupId: true, assessmentId: true })
  .extend({
    lessonSessionId: field.id(),
  })

export const removeResourceAssignmentInputSchema = z.object({
  assignmentId: field.id(),
})

export const registerAttachmentInputSchema = objectFromSchema(attachmentSchema)
  .extend({ purpose: attachmentPurposeSchema.optional() })
  .omit({ uploadedById: true })

export const removeAttachmentInputSchema = z.object({
  attachmentId: field.id(),
})

export const correctHumanIdentifierInputSchema = z.object({ group: z.enum(['students', 'teachers', 'guardians', 'staff']), entityId: z.string().min(1), expectedIdentifier: z.string().nullable(), identifier: z.string().nullable(), requestId: z.string().min(1).max(200) })

export const assignStaffInputSchema = objectFromSchema(staffAssignmentSchema)
