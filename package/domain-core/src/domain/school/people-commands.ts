import { z } from 'zod'
import { teacherAssignmentBaseSchema } from './teacher-assignment'

const id = z.string().trim().min(1)
const clearableText = z.string().trim().min(1).nullable().optional()

/**
 * Staff edit of a teacher's identity and contact details. Omitted fields keep their value and `null` clears one.
 * The account link, signature and active status have their own commands.
 */
export const updateTeacherProfileSchema = z.object({
  teacherId: id,
  firstName: z.string().trim().min(1).optional(),
  lastName: z.string().trim().min(1).optional(),
  identifier: z.string().nullable().optional(),
  sourceFullName: clearableText,
  email: clearableText,
  phone: clearableText,
  photoUrl: clearableText,
}).strict()

export const updateTeacherStatusSchema = z.object({ teacherId: id, isActive: z.boolean() }).strict()

/** Creates or updates a teacher's class or subject assignment. */
export const assignTeacherSchema = teacherAssignmentBaseSchema.omit({ createdAt: true, updatedAt: true }).strict()

export const removeTeacherSchema = z.object({ teacherId: id }).strict()
export const removeTeacherAssignmentSchema = z.object({ teacherAssignmentId: id }).strict()
export const removeStaffMemberSchema = z.object({ staffId: id }).strict()
export const removeStaffAssignmentSchema = z.object({ staffAssignmentId: id }).strict()
export const removeGuardianSchema = z.object({ guardianId: id }).strict()
export const removeClassGroupSchema = z.object({ classGroupId: id }).strict()

export type UpdateTeacherProfileInput = z.input<typeof updateTeacherProfileSchema>
export type UpdateTeacherStatusInput = z.input<typeof updateTeacherStatusSchema>
export type AssignTeacherInput = z.input<typeof assignTeacherSchema>
export type RemoveTeacherInput = z.input<typeof removeTeacherSchema>
export type RemoveTeacherAssignmentInput = z.input<typeof removeTeacherAssignmentSchema>
export type RemoveStaffMemberInput = z.input<typeof removeStaffMemberSchema>
export type RemoveStaffAssignmentInput = z.input<typeof removeStaffAssignmentSchema>
export type RemoveGuardianInput = z.input<typeof removeGuardianSchema>
export type RemoveClassGroupInput = z.input<typeof removeClassGroupSchema>
