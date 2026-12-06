import { z } from 'zod'

import { parseDomain, zodDate } from '../shared/utils'

export const VALID_BLOOD_TYPES = ['A+', 'A-', 'B+', 'B-', 'AB+', 'AB-', 'O+', 'O-'] as const
export type BloodType = typeof VALID_BLOOD_TYPES[number]

export const studentHealthProfileBaseSchema = z.object({
  id: z.string().trim().min(1, 'id must not be blank'),
  schoolId: z.string().trim().min(1, 'schoolId must not be blank'),
  studentId: z.string().trim().min(1, 'studentId must not be blank'),
  bloodType: z.enum(VALID_BLOOD_TYPES).nullable().optional().transform(v => v === null ? undefined : v),
  allergies: z.string().trim().min(1, 'allergies must not be blank').nullable().optional().transform(v => v === null ? undefined : v),
  emergencyProtocols: z.string().trim().min(1, 'emergencyProtocols must not be blank').nullable().optional().transform(v => v === null ? undefined : v),
  createdAt: zodDate().default(() => new Date()),
  updatedAt: zodDate().default(() => new Date()),
})

function refineStudentHealthProfile(data: any, ctx: z.RefinementCtx) {
  if (data.createdAt && data.updatedAt && data.updatedAt.getTime() < data.createdAt.getTime()) {
    ctx.addIssue({
      code: z.ZodIssueCode.custom,
      message: 'updatedAt must not be before createdAt',
    })
  }
}

export const studentHealthProfileSchema = studentHealthProfileBaseSchema.superRefine(refineStudentHealthProfile)

export type StudentHealthProfileData = z.infer<typeof studentHealthProfileSchema>
export type StudentHealthProfileInput = z.input<typeof studentHealthProfileSchema>

export const studentHealthProfileCreateSchema = studentHealthProfileBaseSchema.omit({ createdAt: true, updatedAt: true }).superRefine(refineStudentHealthProfile)
export const studentHealthProfileUpdateSchema = studentHealthProfileBaseSchema.partial().required({ id: true }).superRefine(refineStudentHealthProfile)

/**
 * Contains emergency health information that requires access controls
 * independent from the general student directory profile.
 */
export class StudentHealthProfile {
  readonly data: StudentHealthProfileData

  constructor(args: StudentHealthProfileInput) {
    this.data = parseDomain(studentHealthProfileSchema, args)
  }

  get id() { return this.data.id }
  get schoolId() { return this.data.schoolId }
  get studentId() { return this.data.studentId }
  get bloodType() { return this.data.bloodType }
  get allergies() { return this.data.allergies }
  get emergencyProtocols() { return this.data.emergencyProtocols }
  get createdAt() { return this.data.createdAt }
  get updatedAt() { return this.data.updatedAt }
}
