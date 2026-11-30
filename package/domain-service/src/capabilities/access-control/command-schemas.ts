import { permissionScopeSelectionsSchema, staffManualPermissionAssignmentBaseSchema, staffPermissionProfileSchema } from '@edaya/core'
import { z } from 'zod'
import { field, objectFromSchema } from '../shared/command-schema-fields'

/** Command input schemas for this capability; the API names them for OpenAPI. */

export const relinkActorSubjectInputSchema = z.object({
  subjectId: field.id(),
  staffMemberId: field.id().optional(),
  guardianId: field.id().optional(),
  studentId: field.id().optional(),
  teacherId: field.id().optional(),
}).superRefine((data, ctx) => {
  const targetCount = [data.staffMemberId, data.guardianId, data.studentId, data.teacherId].filter(Boolean).length
  if (targetCount !== 1) {
    ctx.addIssue({
      code: z.ZodIssueCode.custom,
      message: 'Exactly one of staffMemberId, guardianId, studentId, or teacherId is required',
    })
  }
})

export const linkActorSubjectInputSchema = z.object({
  subjectId: field.id(),
  staffMemberId: field.id().optional(),
  guardianId: field.id().optional(),
  studentId: field.id().optional(),
  teacherId: field.id().optional(),
}).superRefine((data, ctx) => {
  const targetCount = [data.staffMemberId, data.guardianId, data.studentId, data.teacherId].filter(Boolean).length
  if (targetCount !== 1) {
    ctx.addIssue({
      code: z.ZodIssueCode.custom,
      message: 'Exactly one of staffMemberId, guardianId, studentId, or teacherId is required',
    })
  }
})

export const unlinkActorSubjectInputSchema = z.object({
  staffMemberId: field.id().optional(),
  guardianId: field.id().optional(),
  studentId: field.id().optional(),
  teacherId: field.id().optional(),
}).superRefine((data, ctx) => {
  const targetCount = [data.staffMemberId, data.guardianId, data.studentId, data.teacherId].filter(Boolean).length
  if (targetCount !== 1) {
    ctx.addIssue({
      code: z.ZodIssueCode.custom,
      message: 'Exactly one of staffMemberId, guardianId, studentId, or teacherId is required',
    })
  }
})

export const staffPermissionAssignmentConfigInputSchema = staffManualPermissionAssignmentBaseSchema.omit({ warnings: true, createdAt: true, updatedAt: true }).extend({ previewOnly: z.boolean().optional() })

export const configurePermissionProfileInputSchema = objectFromSchema(staffPermissionProfileSchema)
  .omit({ sourceKey: true, createdAt: true, updatedAt: true })
  .extend({ previewOnly: z.boolean().optional() })

export const applyStaffPermissionProfileInputSchema = z.object({
  staffId: field.id(),
  profileId: field.id(),
  academicYearId: field.id().optional(),
  customScopes: permissionScopeSelectionsSchema,
  useDefaultScopes: z.boolean(),
  previewOnly: z.boolean().optional(),
})

export const reorderStaffPermissionProfilesInputSchema = z.object({
  academicYearId: field.id(),
  staffId: field.id(),
  profileIds: z.array(field.id()).min(1),
})

export const removeStaffPermissionProfileInputSchema = z.object({
  academicYearId: field.id(),
  staffId: field.id(),
  profileId: field.id(),
})

export const configureStaffPermissionScopeDefaultsInputSchema = z.object({
  staffId: field.id(),
  academicYearId: field.id(),
  scopes: permissionScopeSelectionsSchema,
  previewOnly: z.boolean().optional(),
})

export const removeStaffPermissionInputSchema = z.object({ assignmentId: field.id() })
