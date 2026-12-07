import { AttachmentOwnerKind, attachmentPurposeSchema, attachmentSchema, EnrollmentEndReason, guardianSchema, guardianStudentLinkSchema, ProgressionDecision, studentClassEnrollmentSchema, studentHealthProfileSchema, studentNoteSchema, studentSchema, StudentStatus } from '@edaya/core'
import { z } from 'zod'
import { field, objectFromSchema } from '../shared/command-schema-fields'
import { humanCreationFields, optionalCommandText } from '../shared/command-schemas'

/** Command input schemas for this capability; the API names them for OpenAPI. */

export const registerStudentInputSchema = objectFromSchema(studentSchema).extend(humanCreationFields).omit({
  photoUrl: true,
  subjectId: true,
  status: true,
})

export const enrollStudentInputSchema = objectFromSchema(studentClassEnrollmentSchema)
  .omit({
    academicYearId: true,
    enrollmentIndex: true,
    status: true,
    endedAt: true,
    endReason: true,
    progressionDecision: true,
    previousEnrollmentId: true,
    closedBy: true,
    progressionDecidedAt: true,
    progressionDecidedBy: true,
    progressionNotes: true,
  })

export const closeEnrollmentInputSchema = z.object({
  enrollmentId: field.id(),
  endReason: z.nativeEnum(EnrollmentEndReason),
  endedAt: field.optionalDate(),
})

export const recordProgressionDecisionInputSchema = z.object({
  enrollmentId: field.id(),
  decision: z.nativeEnum(ProgressionDecision),
  decidedAt: field.optionalDate(),
  notes: optionalCommandText(),
})

export const promoteStudentInputSchema = z.object({
  enrollmentId: field.id(),
  nextEnrollmentId: field.id(),
  nextClassGroupId: field.id(),
  effectiveAt: field.date(),
  decidedAt: field.optionalDate(),
  notes: optionalCommandText(),
})

export const transferStudentInputSchema = z.object({
  acknowledgedDroppedSubjectIds: z.array(field.id()).optional(),
  enrollmentId: field.id(),
  nextEnrollmentId: field.id(),
  nextClassGroupId: field.id(),
  effectiveAt: field.date(),
})

export const graduateStudentInputSchema = z.object({
  enrollmentId: field.id(),
  effectiveAt: field.date(),
  decidedAt: field.optionalDate(),
  notes: optionalCommandText(),
})

export const registerGuardianInputSchema = objectFromSchema(guardianSchema).extend(humanCreationFields).extend({
  emailNotificationsEnabled: z.boolean().optional(),
  smsNotificationsEnabled: z.boolean().optional(),
  pushNotificationsEnabled: z.boolean().optional(),
  hasAccess: z.boolean().optional(),
  sendAccountInvitation: field.optionalBoolean(),
}).strict()

export const updateStudentProfileInputSchema = objectFromSchema(studentSchema)
  .partial()
  .omit({ id: true, schoolId: true, status: true, createdAt: true, photoUrl: true, photoAttachmentId: true })
  .extend({
    studentId: field.id(),
  })

export const updateStudentStatusInputSchema = z.object({
  studentId: field.id(),
  status: z.nativeEnum(StudentStatus),
})

export const upsertStudentHealthProfileInputSchema = objectFromSchema(studentHealthProfileSchema)
  .omit({ schoolId: true })
  .extend({ id: field.id().optional() })

export const createStudentNoteInputSchema = objectFromSchema(studentNoteSchema)
  .omit({ schoolId: true, authorStaffId: true })

export const updateStudentNoteInputSchema = objectFromSchema(studentNoteSchema)
  .partial()
  .omit({ id: true, schoolId: true, studentId: true, authorStaffId: true, createdAt: true })
  .extend({
    noteId: field.id(),
  })

export const updateGuardianProfileInputSchema = objectFromSchema(guardianSchema)
  .partial()
  .omit({ id: true, schoolId: true, subjectId: true, createdAt: true })
  .extend({
    emailNotificationsEnabled: z.boolean().optional(),
    smsNotificationsEnabled: z.boolean().optional(),
    pushNotificationsEnabled: z.boolean().optional(),
    hasAccess: z.boolean().optional(),
    guardianId: field.id(),
    studentNotificationPreferences: z.array(z.object({
      studentId: field.id(),
      receivesAcademicReports: z.boolean().optional(),
      receivesAttendanceAlerts: z.boolean().optional(),
    }).strict()).optional(),
  })
  .strict()

export const linkGuardianToStudentInputSchema = objectFromSchema(guardianStudentLinkSchema)
  .omit({ schoolId: true })

export const updateGuardianStudentLinkInputSchema = objectFromSchema(guardianStudentLinkSchema)
  .partial()
  .omit({ id: true, schoolId: true, createdAt: true })

export const createProfilePhotoUploadInputSchema = z.object({
  ownerKind: z.nativeEnum(AttachmentOwnerKind),
  ownerId: field.id(),
  fileName: field.string(),
  mimeType: field.string(),
  sizeBytes: field.positiveNumber(),
  attachmentId: field.id().optional(),
})

export const completeProfilePhotoUploadInputSchema = objectFromSchema(attachmentSchema)
  .extend({ purpose: attachmentPurposeSchema.optional() })
  .omit({ uploadedById: true })

export const submitStudentPhotoInputSchema = z.object({
  requestId: field.id(),
  studentId: field.id(),
  attachmentId: field.id(),
})

export const withdrawStudentPhotoSubmissionInputSchema = z.object({
  requestId: field.id(),
  submissionId: field.id(),
  expectedVersion: field.positiveNumber(),
})

export const reviewStudentPhotoInputSchema = z.object({
  requestId: field.id(),
  submissionId: field.id(),
  expectedVersion: field.positiveNumber(),
  decision: z.enum(['approve', 'reject']),
  rejectionReason: field.optionalString(),
})

export const publishStudentPhotoInputSchema = z.object({
  requestId: field.id(),
  studentId: field.id(),
  attachmentId: field.id(),
})
