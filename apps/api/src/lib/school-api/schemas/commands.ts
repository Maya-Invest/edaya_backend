import { academicPeriodSchema, academicYearSchema, AccountInvitationContactChannel, AccountInvitationKind, announcementSchema, announcementTargetSchema, appendIncidentFollowUpSchema, assessmentResultSchema, assessmentSchema, AttachmentOwnerKind, attachmentPurposeSchema, attachmentSchema, attendanceArrivalSchema, attendanceCallCommandSchema, attendanceCallSchema, AttendanceJustificationStatus, AttendanceStatus, autoBillingSchema, calendarEventSchema, classGroupSchema, classSubjectProgressSchema, gradeScaleRangeSchema as coreGradeScaleRangeSchema, correctAttendanceMarkSchema, DeadlineComplianceStatus, decideMarksCorrectionSchema, decideTeacherCorrectionSchema, disciplinaryActionSchema, DOCUMENT_TEMPLATE_KEYS, editTeacherIncidentSchema, EnrollmentEndReason, gradeLevelSchema, gradeScaleSchema, guardianSchema, guardianStudentLinkSchema, IncidentInvolvementRole, incidentSchema, messageDeliverySchema, PaymentMethod, periodDefinitionSchema, permissionScopeSelectionsSchema, ProgressionDecision, rejectMarksCorrectionSchema, rejectTeacherCorrectionSchema, removeAssessmentSchema, removeDisciplinaryActionSchema, removeIncidentSchema, reportCardResultSchema, requestMarksCorrectionSchema, requestTeacherCorrectionSchema, resourceAssignmentSchema, resourceSchema, reviseMarksCorrectionSchema, reviseTeacherCorrectionSchema, saveTeacherLogbookSchema, scheduleSchema, SCHOOL_ISSUANCE_ASSET_PURPOSES, SCHOOL_PUBLIC_BRANDING_PURPOSES, schoolPhonePolicySchema, schoolSchema, staffAssignmentSchema, staffManualPermissionAssignmentBaseSchema, staffMemberSchema, staffPermissionProfileSchema, studentClassEnrollmentSchema, studentDisciplinaryActionSchema, StudentDisciplinaryActionStatus, studentHealthProfileSchema, studentIncidentInvolvementSchema, studentNoteSchema, studentSchema, StudentStatus, subjectCategorySchema, subjectMatterSchema, subjectSchema, takeOverTeacherIncidentSchema, teacherSchema, updateAssessmentSchema, updateIncidentSchema, updateLessonSessionSchema, validateTeacherLogbookSchema, zodDate } from '@edaya/core'
import { EVENT_NOTIFICATION_TEMPLATE_KEYS, NOTIFICATION_TEMPLATE_KEYS } from '@edaya/service'
import { z } from '@hono/zod-openapi'
import { field, namedObjectSchema, objectFromSchema } from './helpers'

const optionalText = () => z.string().optional()
const attendanceByStudentSchema = z.record(field.id(), field.enumValue(AttendanceStatus))

export const gradeLevelConfigCommandSchema = objectFromSchema(gradeLevelSchema).omit({ gradingPolicies: true, reportSettings: true }).openapi('GradeLevelConfigCommand')

export const periodDefinitionConfigCommandSchema = objectFromSchema(periodDefinitionSchema)
  .omit({ schoolId: true })
  .openapi('PeriodDefinitionConfigCommand')

export const resourceConfigCommandSchema = objectFromSchema(resourceSchema)
  .omit({ schoolId: true })
  .openapi('ResourceConfigCommand')

// Preserve explicit clears until the workflow applies them to the existing subject.
const subjectCommandFields = {
  shortName: subjectSchema.shape.shortName,
  coefficient: subjectSchema.shape.coefficient.innerType(),
  reportModuleId: subjectSchema.shape.reportModuleId.innerType(),
  reportOrder: subjectSchema.shape.reportOrder.removeDefault().optional(),
  expectedReportConfigurationRevision: z.number().int().nonnegative().optional(),
  periodsPerWeek: subjectSchema.shape.periodsPerWeek.innerType(),
  minPeriodSpan: subjectSchema.shape.minPeriodSpan.innerType(),
  maxPeriodSpan: subjectSchema.shape.maxPeriodSpan.innerType(),
  isOptional: z.boolean().optional(),
  color: subjectSchema.shape.color.removeDefault().optional(),
}

export const subjectConfigCommandSchema = objectFromSchema(subjectSchema)
  .omit({ schoolId: true })
  .extend({ ...subjectCommandFields, classSubjectIdsByClassGroupId: z.record(field.id(), field.id()).optional(), expectedParticipationRevisions: z.record(z.string(), z.number().int().nonnegative()).optional() })
  .openapi('SubjectConfigCommand')

export const subjectCategoryConfigCommandSchema = objectFromSchema(subjectCategorySchema)
  .omit({ schoolId: true })
  .openapi('SubjectCategoryConfigCommand')

export const subjectMatterConfigCommandSchema = objectFromSchema(subjectMatterSchema)
  .openapi('SubjectMatterConfigCommand')

export const disciplinaryActionConfigCommandSchema = objectFromSchema(disciplinaryActionSchema)
  .omit({ schoolId: true })
  .openapi('DisciplinaryActionConfigCommand')

export const relinkActorSubjectCommandSchema = z.object({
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
}).openapi('RelinkActorSubjectCommand')

export const requestAttendanceJustificationCommandSchema = z.object({
  studentId: field.id(),
  attendanceId: field.id(),
  reason: field.text(),
}).openapi('RequestAttendanceJustificationCommand')

export const registerSchoolCommandSchema = objectFromSchema(schoolSchema)
  .extend({
    country: z.string().nullable().optional(),
    city: z.string().nullable().optional(),
  })
  .openapi('RegisterSchoolCommand')

export const updateSchoolConfigurationCommandSchema = objectFromSchema(schoolSchema)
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
  .openapi('UpdateSchoolConfigurationCommand')

export const createAcademicYearCommandSchema = objectFromSchema(academicYearSchema)
  .omit({ status: true, createdAt: true })
  .openapi('CreateAcademicYearCommand')

export const publishAcademicYearCommandSchema = z.object({
  academicYearId: field.id(),
}).openapi('PublishAcademicYearCommand')

export const archiveAcademicYearCommandSchema = z.object({
  academicYearId: field.id(),
}).openapi('ArchiveAcademicYearCommand')

export const publishAcademicPeriodCommandSchema = z.object({
  academicPeriodId: field.id(),
}).openapi('PublishAcademicPeriodCommand')

export const createAcademicPeriodCommandSchema = objectFromSchema(academicPeriodSchema)
  .openapi('CreateAcademicPeriodCommand')

export const createClassGroupCommandSchema = objectFromSchema(classGroupSchema)
  .openapi('CreateClassGroupCommand')

export const updateClassGroupConfigurationCommandSchema = objectFromSchema(classGroupSchema)
  .partial()
  .omit({ id: true, schoolId: true, academicYearId: true, gradeLevelId: true, createdAt: true })
  .extend({
    classGroupId: field.id(),
  })
  .openapi('UpdateClassGroupConfigurationCommand')

// Apply the entity creation timestamp only when the command actually writes.
// Generating it during request parsing changes the fingerprint on an HTTP retry.
const humanCreationFields = {
  requestId: z.string().min(1).max(200),
  id: field.id().optional(),
  createdAt: zodDate().optional(),
}

export const registerStaffMemberCommandSchema = objectFromSchema(staffMemberSchema).extend(humanCreationFields).extend({
  sendAccountInvitation: field.optionalBoolean(),
}).openapi('RegisterStaffMemberCommand')

export const registerTeacherCommandSchema = objectFromSchema(teacherSchema).extend(humanCreationFields).openapi('RegisterTeacherCommand')

export const updateStaffMemberStatusCommandSchema = z.object({
  staffId: field.id(),
  isActive: field.boolean(),
}).openapi('UpdateStaffMemberStatusCommand')

export const updateTeacherSelfProfileCommandSchema = z.object({
  firstName: field.text(),
  lastName: field.text(),
  email: field.nullableText(),
  phone: field.nullableText(),
}).openapi('UpdateTeacherSelfProfileCommand')

export const updateStaffMemberProfileCommandSchema = objectFromSchema(staffMemberSchema)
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
  .openapi('UpdateStaffMemberProfileCommand')

export const linkActorSubjectCommandSchema = z.object({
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
}).openapi('LinkActorSubjectCommand')

export const unlinkActorSubjectCommandSchema = z.object({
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
}).openapi('UnlinkActorSubjectCommand')

export const sendAccountInvitationCommandSchema = z.object({
  kind: field.enumValue(AccountInvitationKind),
  targetId: field.id(),
  locale: z.enum(['fr', 'en']).optional(),
  phoneMethod: z.enum(['sms', 'whatsapp']).optional(),
  contactChannel: field.enumValue(AccountInvitationContactChannel).optional(),
  contactValue: z.string().trim().min(1),
}).openapi('SendAccountInvitationCommand')

export const resendAccountInvitationCommandSchema = z.object({
  locale: z.enum(['fr', 'en']).optional(),
  phoneMethod: z.enum(['sms', 'whatsapp']).optional(),
  contactChannel: field.enumValue(AccountInvitationContactChannel).optional(),
  contactValue: field.optionalString(),
  invitationId: field.id(),
}).openapi('ResendAccountInvitationCommand')

export const revokeAccountInvitationCommandSchema = z.object({
  invitationId: field.id(),
}).openapi('RevokeAccountInvitationCommand')

export const assignStaffToClassCommandSchema = objectFromSchema(staffAssignmentSchema)
  .omit({ classSubjectId: true, lessonSessionId: true, assessmentId: true })
  .extend({
    classGroupId: field.id(),
  })
  .openapi('AssignStaffToClassCommand')

export const assignStaffToClassSubjectCommandSchema = objectFromSchema(staffAssignmentSchema)
  .omit({ classGroupId: true, lessonSessionId: true, assessmentId: true })
  .extend({
    classSubjectId: field.id(),
  })
  .openapi('AssignStaffToClassSubjectCommand')

export const assignStaffToLessonSessionCommandSchema = objectFromSchema(staffAssignmentSchema)
  .omit({ classGroupId: true, classSubjectId: true, assessmentId: true })
  .extend({
    lessonSessionId: field.id(),
  })
  .openapi('AssignStaffToLessonSessionCommand')

export const staffPermissionAssignmentConfigCommandSchema = staffManualPermissionAssignmentBaseSchema.omit({ warnings: true, createdAt: true, updatedAt: true }).extend({ previewOnly: z.boolean().optional() }).openapi('StaffPermissionAssignmentConfigCommand')

export const configurePermissionProfileCommandSchema = objectFromSchema(staffPermissionProfileSchema)
  .omit({ sourceKey: true, createdAt: true, updatedAt: true })
  .extend({ previewOnly: z.boolean().optional() })
  .openapi('ConfigurePermissionProfileCommand')

export const applyStaffPermissionProfileCommandSchema = z.object({
  staffId: field.id(),
  profileId: field.id(),
  academicYearId: field.id().optional(),
  customScopes: permissionScopeSelectionsSchema,
  useDefaultScopes: z.boolean(),
  previewOnly: z.boolean().optional(),
}).openapi('ApplyStaffPermissionProfileCommand')

export const reorderStaffPermissionProfilesCommandSchema = z.object({
  academicYearId: field.id(),
  staffId: field.id(),
  profileIds: z.array(field.id()).min(1),
}).openapi('ReorderStaffPermissionProfilesCommand')

export const removeStaffPermissionProfileCommandSchema = z.object({
  academicYearId: field.id(),
  staffId: field.id(),
  profileId: field.id(),
}).openapi('RemoveStaffPermissionProfileCommand')

export const assignResourceToClassCommandSchema = objectFromSchema(resourceAssignmentSchema)
  .omit({ lessonSessionId: true, assessmentId: true })
  .extend({
    classGroupId: field.id(),
  })
  .openapi('AssignResourceToClassCommand')

export const assignResourceToLessonSessionCommandSchema = objectFromSchema(resourceAssignmentSchema)
  .omit({ classGroupId: true, assessmentId: true })
  .extend({
    lessonSessionId: field.id(),
  })
  .openapi('AssignResourceToLessonSessionCommand')

export const removeResourceAssignmentCommandSchema = z.object({
  assignmentId: field.id(),
}).openapi('RemoveResourceAssignmentCommand')

export const registerAttachmentCommandSchema = objectFromSchema(attachmentSchema)
  .extend({ purpose: attachmentPurposeSchema.optional() })
  .omit({ uploadedById: true })
  .openapi('RegisterAttachmentCommand')

export const removeAttachmentCommandSchema = z.object({
  attachmentId: field.id(),
}).openapi('RemoveAttachmentCommand')

export const registerStudentCommandSchema = objectFromSchema(studentSchema).extend(humanCreationFields).omit({
  photoUrl: true,
  subjectId: true,
  status: true,
}).openapi('RegisterStudentCommand')

export const enrollStudentCommandSchema = objectFromSchema(studentClassEnrollmentSchema)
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
  .openapi('EnrollStudentCommand')

export const closeEnrollmentCommandSchema = z.object({
  enrollmentId: field.id(),
  endReason: z.nativeEnum(EnrollmentEndReason),
  endedAt: field.optionalDate(),
}).openapi('CloseEnrollmentCommand')

export const recordProgressionDecisionCommandSchema = z.object({
  enrollmentId: field.id(),
  decision: z.nativeEnum(ProgressionDecision),
  decidedAt: field.optionalDate(),
  notes: optionalText(),
}).openapi('RecordProgressionDecisionCommand')

export const promoteStudentCommandSchema = z.object({
  enrollmentId: field.id(),
  nextEnrollmentId: field.id(),
  nextClassGroupId: field.id(),
  effectiveAt: field.date(),
  decidedAt: field.optionalDate(),
  notes: optionalText(),
}).openapi('PromoteStudentCommand')

export const transferStudentCommandSchema = z.object({
  acknowledgedDroppedSubjectIds: z.array(field.id()).optional(),
  enrollmentId: field.id(),
  nextEnrollmentId: field.id(),
  nextClassGroupId: field.id(),
  effectiveAt: field.date(),
}).openapi('TransferStudentCommand')

export const graduateStudentCommandSchema = z.object({
  enrollmentId: field.id(),
  effectiveAt: field.date(),
  decidedAt: field.optionalDate(),
  notes: optionalText(),
}).openapi('GraduateStudentCommand')

export const registerGuardianCommandSchema = objectFromSchema(guardianSchema).extend(humanCreationFields).extend({
  emailNotificationsEnabled: z.boolean().optional(),
  smsNotificationsEnabled: z.boolean().optional(),
  pushNotificationsEnabled: z.boolean().optional(),
  hasAccess: z.boolean().optional(),
  sendAccountInvitation: field.optionalBoolean(),
}).strict().openapi('RegisterGuardianCommand')

export const updateStudentProfileCommandSchema = objectFromSchema(studentSchema)
  .partial()
  .omit({ id: true, schoolId: true, status: true, createdAt: true, photoUrl: true, photoAttachmentId: true })
  .extend({
    studentId: field.id(),
  })
  .openapi('UpdateStudentProfileCommand')

export const updateStudentStatusCommandSchema = z.object({
  studentId: field.id(),
  status: z.nativeEnum(StudentStatus),
}).openapi('UpdateStudentStatusCommand')

export const upsertStudentHealthProfileCommandSchema = objectFromSchema(studentHealthProfileSchema)
  .omit({ schoolId: true })
  .extend({ id: field.id().optional() })
  .openapi('UpsertStudentHealthProfileCommand')

export const createStudentNoteCommandSchema = objectFromSchema(studentNoteSchema)
  .omit({ schoolId: true, authorStaffId: true })
  .openapi('CreateStudentNoteCommand')

export const updateStudentNoteCommandSchema = objectFromSchema(studentNoteSchema)
  .partial()
  .omit({ id: true, schoolId: true, studentId: true, authorStaffId: true, createdAt: true })
  .extend({
    noteId: field.id(),
  })
  .openapi('UpdateStudentNoteCommand')

export const updateGuardianProfileCommandSchema = objectFromSchema(guardianSchema)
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
  .openapi('UpdateGuardianProfileCommand')

export const linkGuardianToStudentCommandSchema = objectFromSchema(guardianStudentLinkSchema)
  .omit({ schoolId: true })
  .openapi('LinkGuardianToStudentCommand')

export const updateGuardianStudentLinkCommandSchema = objectFromSchema(guardianStudentLinkSchema)
  .partial()
  .omit({ id: true, schoolId: true, createdAt: true })
  .openapi('UpdateGuardianStudentLinkCommand')

export const removeSubjectMatterCommandSchema = z.object({ subjectMatterId: field.id() }).openapi('RemoveSubjectMatterCommand')

export const removeSubjectCommandSchema = z.object({
  subjectId: field.id(),
}).openapi('RemoveSubjectCommand')

export const updateSubjectCommandSchema = objectFromSchema(subjectSchema)
  .omit({ id: true, schoolId: true, gradeLevelId: true, academicYearId: true, createdAt: true })
  .partial()
  .extend({ ...subjectCommandFields, subjectId: field.id(), expectedParticipationRevisions: z.record(z.string(), z.number().int().nonnegative()).optional() })
  .openapi('UpdateSubjectCommand')

export const setClassSubjectOfferedCommandSchema = z.object({
  classSubjectId: field.id(),
  isOffered: z.boolean(),
  expectedParticipationRevision: z.number().int().nonnegative(),
}).openapi('SetClassSubjectOfferedCommand')

export const configureClassSubjectTimetableCommandSchema = z.object({
  classSubjectId: field.id(),
  periodsPerWeek: z.number().int().positive().nullable().optional(),
  minPeriodSpan: z.number().int().positive().nullable().optional(),
  maxPeriodSpan: z.number().int().positive().nullable().optional(),
}).openapi('ConfigureClassSubjectTimetableCommand')

export const recordLessonSessionProgressCommandSchema = objectFromSchema(classSubjectProgressSchema)
  .omit({ recordedByStaffId: true, legacyPercentage: true })
  .extend({ completed: z.boolean() })
  .strict()
  .openapi('RecordLessonSessionProgressCommand')

export const createScheduleCommandSchema = objectFromSchema(scheduleSchema)
  .openapi('CreateScheduleCommand')

export const saveScheduleCommandSchema = z.object({
  schedule: objectFromSchema(scheduleSchema),
  materialize: z.boolean().optional(),
}).openapi('SaveScheduleCommand')

export const materializeScheduleCommandSchema = z.object({
  scheduleId: field.id(),
}).openapi('MaterializeScheduleCommand')

export const createCalendarEventCommandSchema = objectFromSchema(calendarEventSchema)
  .openapi('CreateCalendarEventCommand')

export const cancelLessonSessionCommandSchema = z.object({
  lessonSessionId: field.id(),
}).openapi('CancelLessonSessionCommand')

export const rescheduleOccurrenceCommandSchema = z.object({
  lessonSessionId: field.id().optional(),
  startsAt: field.date(),
  endsAt: field.date(),
}).openapi('RescheduleOccurrenceCommand')

const timetableGenerationOptionsSchema = z.object({
  generationMode: z.enum(['weekly', 'free']).optional(),
  enforceWorkloadFulfillment: z.boolean().optional(),
  excludeBreakSlots: z.boolean().optional(),
  minDayGapSameSubject: z.number().int().nonnegative().optional(),
  preferredPeriodDefinitionIds: z.array(field.id()).optional(),
  allowUnassignedTeacherPlacements: z.boolean().optional(),
  useHomeroomTeacherFallback: z.boolean().optional(),
}).openapi('TimetableGenerationOptions')

const timetablePlacementParametersSchema = z.object({
  periodsPerWeekByClassSubjectId: z.record(field.id(), z.number().int().positive()).optional(),
  minPeriodSpanByClassSubjectId: z.record(field.id(), z.number().int().positive()).optional(),
  maxPeriodSpanByClassSubjectId: z.record(field.id(), z.number().int().positive()).optional(),
}).openapi('TimetablePlacementParameters')

export const generateClassGroupTimetableCommandSchema = z.object({
  classGroupId: field.id(),
  academicYearId: field.id(),
  startDate: field.date(),
  endDate: field.date(),
  placementParameters: timetablePlacementParametersSchema.optional(),
  options: timetableGenerationOptionsSchema.optional(),
}).openapi('GenerateClassGroupTimetableCommand')

export const generateSchoolTimetableCommandSchema = generateClassGroupTimetableCommandSchema
  .omit({ classGroupId: true })
  .extend({ classGroupIds: z.array(field.id()).min(1).optional() })
  .openapi('GenerateSchoolTimetableCommand')

// Staff record a mark against an occurrence; the service resolves the school and attendance sheet.
const attendanceMarkFields = {
  id: field.id(),
  studentId: field.id(),
  status: z.nativeEnum(AttendanceStatus),
  createdAt: zodDate().optional(),
}

export const recordAttendanceCommandSchema = z.object({
  ...attendanceMarkFields,
  lessonSessionId: field.id(),
}).openapi('RecordAttendanceCommand')

export const recordDailyAttendanceCommandSchema = z.object({
  ...attendanceMarkFields,
  classGroupId: field.id(),
  date: zodDate(),
}).openapi('RecordDailyAttendanceCommand')

export const reviewAttendanceJustificationCommandSchema = z.object({
  studentId: field.id(),
  attendanceId: field.id().optional(),
  lessonSessionId: field.id().optional(),
  assessmentId: field.id().optional(),
  decision: z.union([
    z.literal(AttendanceJustificationStatus.Excused),
    z.literal(AttendanceJustificationStatus.Rejected),
  ]),
  reason: field.text(),
  notes: z.string().nullable().optional(),
  reviewedAt: field.optionalDate(),
}).refine(input => [input.attendanceId, input.lessonSessionId, input.assessmentId].filter(Boolean).length === 1, { message: 'Exactly one attendance anchor is required' }).openapi('ReviewAttendanceJustificationCommand')

export const recordLessonSessionAttendanceCommandSchema = z.object({
  lessonSessionId: field.id(),
  attendanceByStudent: attendanceByStudentSchema,
  createdAt: field.optionalDate(),
}).openapi('RecordLessonSessionAttendanceCommand')

export const recordClassDailyAttendanceCommandSchema = z.object({
  classGroupId: field.id(),
  date: field.date(),
  attendanceByStudent: attendanceByStudentSchema,
  createdAt: field.optionalDate(),
}).openapi('RecordClassDailyAttendanceCommand')

const gradeScaleRangeCommandSchema = objectFromSchema(coreGradeScaleRangeSchema)
  .openapi('GradeScaleRangeCommandValue')

export const configureGradingCommandSchema = z.object({
  requestId: field.id(),
  gradeLevelId: field.id(),
  academicYearId: field.id(),
  expectedScaleRevision: z.number().int().nonnegative().optional(),
  scaleId: field.id(),
  expectedRevision: z.number().int().nonnegative(),
  confirmed: z.boolean(),
}).openapi('ConfigureGradingCommand')
export const retryGradingCommandSchema = configureGradingCommandSchema.pick({ requestId: true, gradeLevelId: true, academicYearId: true, expectedRevision: true }).openapi('RetryGradingCommand')

export const createGradeScaleCommandSchema = objectFromSchema(gradeScaleSchema)
  .extend({
    ranges: z.array(gradeScaleRangeCommandSchema).min(1),
  })
  .openapi('CreateGradeScaleCommand')

export const createAssessmentCommandSchema = objectFromSchema(assessmentSchema).omit({ marksStatus: true, marksRevision: true, marksReview: true }).omit({ completedAt: true }).openapi('CreateAssessmentCommand')

export const submitAssessmentMarksCommandSchema = z.object({
  requestId: z.string().trim().min(1).max(200),
  assessmentId: z.string().trim().min(1),
  expectedRevision: z.number().int().nonnegative(),
}).openapi('SubmitAssessmentMarksCommand')
export const requestAssessmentMarksCorrectionCommandSchema = requestMarksCorrectionSchema.openapi('RequestAssessmentMarksCorrectionCommand')
export const approveAssessmentMarksCorrectionCommandSchema = decideMarksCorrectionSchema.openapi('ApproveAssessmentMarksCorrectionCommand')
export const rejectAssessmentMarksCorrectionCommandSchema = rejectMarksCorrectionSchema.openapi('RejectAssessmentMarksCorrectionCommand')
export const withdrawAssessmentMarksCorrectionCommandSchema = decideMarksCorrectionSchema.openapi('WithdrawAssessmentMarksCorrectionCommand')

export const completeAssessmentCommandSchema = z.object({
  assessmentId: field.id(),
  completedAt: field.optionalDate(),
}).openapi('CompleteAssessmentCommand')

export const recordAssessmentResultCommandSchema = objectFromSchema(assessmentResultSchema).omit({ revision: true, originalEntry: true, calculation: true }).extend({ requestId: z.string().trim().min(1).max(200), expectedRevision: z.number().int().nonnegative(), expectedGradingRevision: z.number().int().nonnegative().optional() }).omit({ status: true, notes: true, createdBy: true, createdAt: true }).openapi('RecordAssessmentResultCommand')

export const recordAssessmentResultsCommandSchema = z.object({ requestId: z.string().trim().min(1).max(200), assessmentId: z.string().trim().min(1), expectedRevision: z.number().int().nonnegative(), expectedGradingRevision: z.number().int().nonnegative().optional(), results: z.array(objectFromSchema(assessmentResultSchema).omit({ revision: true, originalEntry: true, calculation: true }).omit({ assessmentId: true, createdBy: true, createdAt: true })).min(1).max(500) }).openapi('RecordAssessmentResultsCommand')

export const recordAssessmentResultComplianceCommandSchema = objectFromSchema(assessmentResultSchema).omit({ revision: true, originalEntry: true, calculation: true }).extend({ requestId: z.string().trim().min(1).max(200), expectedRevision: z.number().int().nonnegative() }).omit({ score: true, designation: true, createdBy: true, createdAt: true }).extend({
  status: z.nativeEnum(DeadlineComplianceStatus),
}).openapi('RecordAssessmentResultComplianceCommand')

export const generateReportCardResultCommandSchema = objectFromSchema(reportCardResultSchema)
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
  .openapi('GenerateReportCardResultCommand')

export const writeHomeroomReportCommentCommandSchema = z.object({
  requestId: z.string().trim().min(1).max(200),
  expectedVersion: z.number().int().nonnegative(),
  id: field.id(),
  teacherComment: field.text(),
}).openapi('WriteHomeroomReportCommentCommand')

export const writeReportCardSectionCommentsCommandSchema = z.object({
  requestId: z.string().trim().min(1).max(200),
  expectedVersion: z.number().int().nonnegative(),
  id: field.id(),
  sections: z.array(z.object({
    sectionId: field.id(),
    comment: field.nullableText(),
  })).min(1),
}).openapi('WriteReportCardSectionCommentsCommand')

export const publishReportCardResultCommandSchema = z.object({
  reviewedReportConfigurationRevision: z.number().int().nonnegative(),
  reviewedGradingRevision: z.number().int().positive().optional(),
  reviewedDraftVersion: z.number().int().positive().optional(),
  id: field.id(),
  studentId: field.id(),
  periodId: field.id(),
  publishedAt: field.optionalDate(),
}).openapi('PublishReportCardResultCommand')

export const renderClassLogbookCommandSchema = z.object({
  classGroupId: field.id(),
  academicPeriodId: field.id().optional(),
  classSubjectId: field.id().optional(),
  locale: z.enum(['fr', 'en']).optional(),
  requestId: field.id().optional(),
}).openapi('RenderClassLogbookCommand')

const documentStaffFieldsSchema = z.object({
  recipient: z.string().min(1).optional(),
  date: z.string().min(1).optional(),
  location: z.string().min(1).optional(),
  reason: z.string().min(1).optional(),
}).optional()

export const requestDocumentIssuanceCommandSchema = z.object({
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
}).openapi('RequestDocumentIssuanceCommand')

export const requestDocumentIssuanceBatchCommandSchema = z.object({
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
}).openapi('RequestDocumentIssuanceBatchCommand')

export const retryDocumentIssuanceCommandSchema = z.object({
  requestId: field.id(),
  issuanceId: field.id(),
}).openapi('RetryDocumentIssuanceCommand')

export const correctDocumentIssuanceCommandSchema = requestDocumentIssuanceCommandSchema.extend({
  issuanceId: field.id(),
}).openapi('CorrectDocumentIssuanceCommand')

export const voidDocumentIssuanceCommandSchema = z.object({
  requestId: field.id(),
  issuanceId: field.id(),
  reason: field.text(),
}).openapi('VoidDocumentIssuanceCommand')

export const previewDocumentCommandSchema = requestDocumentIssuanceCommandSchema.openapi('PreviewDocumentCommand')

export const createSchoolIssuanceAssetUploadCommandSchema = z.object({
  purpose: z.enum(SCHOOL_ISSUANCE_ASSET_PURPOSES),
  fileName: field.string(),
  mimeType: field.string(),
  sizeBytes: field.positiveNumber(),
  attachmentId: field.id().optional(),
}).openapi('CreateSchoolIssuanceAssetUploadCommand')

export const completeSchoolIssuanceAssetUploadCommandSchema = objectFromSchema(attachmentSchema)
  .extend({ purpose: z.enum(SCHOOL_ISSUANCE_ASSET_PURPOSES) })
  .omit({ uploadedById: true })
  .openapi('CompleteSchoolIssuanceAssetUploadCommand')

export const clearSchoolIssuanceAssetCommandSchema = z.object({
  purpose: z.enum(SCHOOL_ISSUANCE_ASSET_PURPOSES),
}).openapi('ClearSchoolIssuanceAssetCommand')

export const recordIncidentCommandSchema = objectFromSchema(incidentSchema)
  .omit({
    reporterId: true,
    status: true,
    resolutionNotes: true,
    resolvedAt: true,
    resolvedByStaffId: true,
  })
  .openapi('RecordIncidentCommand')

export const addStudentInvolvementCommandSchema = objectFromSchema(studentIncidentInvolvementSchema)
  .openapi('AddStudentInvolvementCommand')

export const applyDisciplinaryActionCommandSchema = objectFromSchema(studentDisciplinaryActionSchema)
  .omit({
    assignedByStaffId: true,
    status: true,
  })
  .openapi('ApplyDisciplinaryActionCommand')

export const updateStudentDisciplinaryActionStatusCommandSchema = z.object({
  studentDisciplinaryActionId: field.id(),
  status: z.nativeEnum(StudentDisciplinaryActionStatus),
  updatedAt: field.optionalDate(),
}).openapi('UpdateStudentDisciplinaryActionStatusCommand')

export const resolveIncidentCommandSchema = z.object({
  incidentId: field.id(),
  resolutionNotes: optionalText(),
  resolvedAt: field.optionalDate(),
}).openapi('ResolveIncidentCommand')

const resolveIncidentInvolvementCommandSchema = z.object({
  id: field.id(),
  studentId: field.id(),
  role: z.nativeEnum(IncidentInvolvementRole),
  notes: z.string().nullable().optional(),
  createdAt: field.optionalDate(),
}).openapi('ResolveIncidentInvolvementCommandValue')

const resolveIncidentSanctionCommandSchema = objectFromSchema(studentDisciplinaryActionSchema)
  .pick({
    id: true,
    studentId: true,
    disciplinaryActionId: true,
    startsAt: true,
    endsAt: true,
    notes: true,
  })
  .extend({
    createdAt: field.optionalDate(),
  })
  .openapi('ResolveIncidentSanctionCommandValue')

export const resolveIncidentWithOutcomesCommandSchema = z.object({
  incidentId: field.id(),
  resolutionNotes: optionalText(),
  involvedStudents: z.array(resolveIncidentInvolvementCommandSchema).min(1),
  sanctions: z.array(resolveIncidentSanctionCommandSchema).optional(),
}).openapi('ResolveIncidentWithOutcomesCommand')

const retiredFinanceCommandSchema = z.object({
  id: field.id().optional(),
}).passthrough()

export const createFeeCommandSchema = retiredFinanceCommandSchema.openapi('CreateFeeCommand')
export const assignFeeToStudentCommandSchema = retiredFinanceCommandSchema.openapi('AssignFeeToStudentCommand')
export const cancelPaymentCommandSchema = retiredFinanceCommandSchema.openapi('CancelPaymentCommand')
export const adjustStudentFeeCommandSchema = retiredFinanceCommandSchema.openapi('AdjustStudentFeeCommand')
export const cancelStudentFeeCommandSchema = retiredFinanceCommandSchema.openapi('CancelStudentFeeCommand')

const catalogInstallmentTemplateCommandSchema = namedObjectSchema('CatalogInstallmentTemplateCommandValue', {
  label: field.text(),
  percentage: field.positiveNumber(),
  dueDate: field.nullableDate(),
})

const oneTimeBillingTermsCommandSchema = namedObjectSchema('OneTimeBillingTermsCommandValue', {
  kind: z.literal('one_time'),
  installments: z.array(catalogInstallmentTemplateCommandSchema).optional(),
  singleDueDate: field.nullableDate(),
})

export const createCatalogServiceCommandSchema = z.object({
  id: field.id(),
  academicYearId: field.id(),
  name: field.text(),
  shortName: z.string().optional(),
  description: optionalText(),
  category: optionalText(),
  autoBilling: autoBillingSchema.optional(),
  defaultPrice: field.positiveNumber(),
  currency: field.text(),
  billingTerms: oneTimeBillingTermsCommandSchema,
  status: optionalText(),
}).openapi('CreateCatalogServiceCommand')

export const updateCatalogServiceCommandSchema = z.object({
  requestId: z.string().trim().min(1).max(200),
  id: field.id(),
  name: optionalText(),
  description: z.string().nullable().optional(),
  category: optionalText(),
  autoBilling: autoBillingSchema.optional(),
  defaultPrice: field.optionalNumber(),
  billingTerms: oneTimeBillingTermsCommandSchema.optional(),
}).openapi('UpdateCatalogServiceCommand')

export const catalogServiceIdCommandSchema = z.object({
  requestId: z.string().trim().min(1).max(200),
  id: field.id(),
}).openapi('CatalogServiceIdCommand')

export const enrollStudentInServiceCommandSchema = z.object({
  id: field.id(),
  studentId: field.id(),
  catalogServiceId: field.id(),
  priceOverride: field.optionalNumber(),
  dueDate: field.optionalDate(),
}).openapi('EnrollStudentInServiceCommand')

export const enrollStudentsInServiceCommandSchema = z.object({
  id: field.id(),
  catalogServiceId: field.id(),
  studentIds: z.array(field.id()).min(1).max(100),
  priceOverride: field.optionalNumber(),
  dueDate: field.optionalDate(),
}).openapi('EnrollStudentsInServiceCommand')

export const cancelServiceEnrollmentCommandSchema = z.object({
  enrollmentId: field.id(),
  reason: field.text(),
}).openapi('CancelServiceEnrollmentCommand')

export const materializeOneTimeChargeCommandSchema = z.object({
  enrollmentId: field.id(),
}).openapi('MaterializeOneTimeChargeCommand')

export const adjustStudentChargeCommandSchema = z.object({
  requestId: z.string().trim().min(1).max(200),
  chargeId: field.id(),
  adjustmentAmount: field.positiveNumber(),
  reason: field.text(),
}).openapi('AdjustStudentChargeCommand')

export const waiveStudentChargeCommandSchema = z.object({
  requestId: z.string().trim().min(1).max(200),
  chargeId: field.id(),
  reason: field.text(),
  waiverAmount: field.optionalNumber(),
}).openapi('WaiveStudentChargeCommand')

export const cancelStudentChargeCommandSchema = z.object({
  requestId: z.string().trim().min(1).max(200),
  chargeId: field.id(),
  reason: field.text(),
}).openapi('CancelStudentChargeCommand')

const allocationTargetCommandSchema = namedObjectSchema('AllocationTargetCommandValue', {
  chargeId: field.id(),
  amount: field.positiveNumber(),
})

export const allocationPlanCommandSchema = z.discriminatedUnion('mode', [
  z.object({ mode: z.literal('account_only') }),
  z.object({ mode: z.literal('fifo') }),
  z.object({ mode: z.literal('targeted'), targets: z.array(allocationTargetCommandSchema).min(1) }),
]).openapi('AllocationPlanCommand')

export const recordPaymentCommandSchema = z.object({
  id: field.id(),
  accountId: field.id().optional(),
  studentId: field.id().optional(),
  academicYearId: field.id().optional(),
  amount: field.positiveNumber(),
  paymentDate: field.date(),
  method: field.enumValue(PaymentMethod),
  reference: optionalText(),
  notes: optionalText(),
  allocation: allocationPlanCommandSchema.optional(),
}).openapi('RecordPaymentCommand')

export const reversePaymentCommandSchema = z.object({
  paymentId: field.id(),
  reverseAllocationIds: z.array(field.id()).optional(),
}).openapi('ReversePaymentCommand')

export const allocateAccountBalanceCommandSchema = z.object({
  id: field.id(),
  accountId: field.id(),
  allocation: allocationPlanCommandSchema,
}).openapi('AllocateAccountBalanceCommand')

export const reverseAllocationCommandSchema = z.object({
  allocationId: field.id(),
}).openapi('ReverseAllocationCommand')

export const refundAvailableBalanceCommandSchema = z.object({
  id: field.id(),
  accountId: field.id(),
  amount: field.positiveNumber(),
  paymentDate: field.date(),
  method: field.enumValue(PaymentMethod),
  reference: optionalText(),
  notes: optionalText(),
}).openapi('RefundAvailableBalanceCommand')

export const createProfilePhotoUploadCommandSchema = z.object({
  ownerKind: z.nativeEnum(AttachmentOwnerKind),
  ownerId: field.id(),
  fileName: field.string(),
  mimeType: field.string(),
  sizeBytes: field.positiveNumber(),
  attachmentId: field.id().optional(),
}).openapi('CreateProfilePhotoUploadCommand')

export const completeProfilePhotoUploadCommandSchema = objectFromSchema(attachmentSchema)
  .extend({ purpose: attachmentPurposeSchema.optional() })
  .omit({ uploadedById: true })
  .openapi('CompleteProfilePhotoUploadCommand')

export const submitStudentPhotoCommandSchema = z.object({
  requestId: field.id(),
  studentId: field.id(),
  attachmentId: field.id(),
}).openapi('SubmitStudentPhotoCommand')

export const withdrawStudentPhotoSubmissionCommandSchema = z.object({
  requestId: field.id(),
  submissionId: field.id(),
  expectedVersion: field.positiveNumber(),
}).openapi('WithdrawStudentPhotoSubmissionCommand')

export const reviewStudentPhotoCommandSchema = z.object({
  requestId: field.id(),
  submissionId: field.id(),
  expectedVersion: field.positiveNumber(),
  decision: z.enum(['approve', 'reject']),
  rejectionReason: field.optionalString(),
}).openapi('ReviewStudentPhotoCommand')

export const publishStudentPhotoCommandSchema = z.object({
  requestId: field.id(),
  studentId: field.id(),
  attachmentId: field.id(),
}).openapi('PublishStudentPhotoCommand')

export const createAnnouncementCommandSchema = objectFromSchema(announcementSchema)
  .omit({
    status: true,
    publishedAt: true,
  })
  .openapi('CreateAnnouncementCommand')

export const addTargetCommandSchema = objectFromSchema(announcementTargetSchema)
  .openapi('AddAnnouncementTargetCommand')

export const publishAnnouncementCommandSchema = z.object({
  announcementId: field.id(),
  publishedAt: field.optionalDate(),
}).openapi('PublishAnnouncementCommand')

export const recordDeliveryCommandSchema = objectFromSchema(messageDeliverySchema)
  .openapi('RecordMessageDeliveryCommand')

export const materializeDeliveriesCommandSchema = z.object({
  announcementId: field.id(),
}).openapi('MaterializeDeliveriesCommand')

export const applyDeliveryEventCommandSchema = z.object({
  deliveryId: field.id(),
  status: z.enum(['sent', 'failed', 'read', 'cancelled']),
  providerMessageId: field.optionalString(),
  failureReason: field.optionalString(),
  occurredAt: field.optionalDate(),
}).openapi('ApplyDeliveryEventCommand')

export const markDeliveryReadCommandSchema = z.object({
  deliveryId: field.id(),
  readAt: field.optionalDate(),
}).openapi('MarkDeliveryReadCommand')

export const updateNotificationContactCommandSchema = z.object({
  notificationEmail: field.optionalString().nullable(),
  notificationPhone: field.optionalString().nullable(),
}).openapi('UpdateNotificationContactCommand')

export const registerPushDeviceCommandSchema = z.object({
  appId: z.enum(['teacher', 'guardian', 'staff', 'student']),
  installationId: z.string().trim().min(1).max(128),
  token: z.string().min(1),
  provider: z.enum(['fcm', 'apns']).default('fcm'),
}).openapi('RegisterPushDeviceCommand')

export const unregisterPushDeviceCommandSchema = z.object({
  appId: z.enum(['teacher', 'guardian', 'staff', 'student']),
  installationId: z.string().trim().min(1).max(128),
  provider: z.enum(['fcm', 'apns']).default('fcm'),
}).openapi('UnregisterPushDeviceCommand')

export const updateSchoolNotificationTemplatesCommandSchema = z.object({
  schoolId: field.id(),
  phonePolicy: schoolPhonePolicySchema.optional(),
  invitationSmsEnabled: z.boolean().optional(),
  templates: z.record(z.string(), z.unknown()).optional().openapi('SchoolNotificationTemplateDocumentPatch', {
    type: 'object',
    additionalProperties: true,
  }),
  expectedUpdatedAt: field.optionalDate(),
}).openapi('UpdateSchoolNotificationTemplatesCommand')

export const resetSchoolNotificationTemplatesCommandSchema = z.object({
  schoolId: field.id(),
  templateKey: z.enum(NOTIFICATION_TEMPLATE_KEYS).optional(),
}).openapi('ResetSchoolNotificationTemplatesCommand')

const notificationEventChannelsSchema = z.object({
  email: z.boolean().optional(),
  push: z.boolean().optional(),
  phone: z.boolean().optional(),
}).strict().openapi('NotificationEventChannels')

/** School notification settings only: message wording is owned by EDaya and cannot be written here. */
export const updateSchoolNotificationConfigurationCommandSchema = z.object({
  schoolId: field.id(),
  defaultLocale: z.enum(['fr', 'en']).optional(),
  events: z.object(Object.fromEntries(EVENT_NOTIFICATION_TEMPLATE_KEYS.map(key => [key, notificationEventChannelsSchema.optional()])) as Record<typeof EVENT_NOTIFICATION_TEMPLATE_KEYS[number], z.ZodOptional<typeof notificationEventChannelsSchema>>).strict().optional(),
  phonePolicy: schoolPhonePolicySchema.optional(),
  invitationSmsEnabled: z.boolean().optional(),
  expectedUpdatedAt: field.optionalDate(),
}).strict().openapi('UpdateSchoolNotificationConfigurationCommand')

export const listClassSubjectAssessmentResultsForPeriodCommandSchema = z.object({
  classSubjectId: field.id(),
  periodId: field.id(),
}).openapi('ListClassSubjectAssessmentResultsForPeriodCommand')

const familyFeedbackAnswerCommandSchema = z.union([
  z.literal(1),
  z.literal(2),
  z.literal(3),
  z.literal(4),
  z.literal(5),
  z.literal('cannot_assess'),
])

const familyFeedbackAnswersCommandSchema = z.record(
  z.string().trim().min(1),
  familyFeedbackAnswerCommandSchema,
)

const familyFeedbackTemplateQuestionCommandSchema = z.object({
  id: z.string().trim().min(1).max(80),
  label: z.string().trim().min(1).max(500),
  description: optionalText(),
  order: z.number().int().nonnegative(),
})

export const createFamilyFeedbackTemplateCommandSchema = z.object({
  requestId: field.id(),
  id: field.id().optional(),
  title: z.string().trim().min(1).max(200),
  description: optionalText(),
  questions: z.array(familyFeedbackTemplateQuestionCommandSchema).min(1).max(20),
  allowComment: z.boolean().optional(),
  isDefault: z.boolean().optional(),
}).openapi('CreateFamilyFeedbackTemplateCommand')

export const updateFamilyFeedbackTemplateCommandSchema = z.object({
  requestId: field.id(),
  id: field.id(),
  title: z.string().trim().min(1).max(200).optional(),
  description: z.string().trim().max(1000).nullable().optional(),
  questions: z.array(familyFeedbackTemplateQuestionCommandSchema).min(1).max(20).optional(),
  allowComment: z.boolean().optional(),
  isDefault: z.boolean().optional(),
}).openapi('UpdateFamilyFeedbackTemplateCommand')

export const archiveFamilyFeedbackTemplateCommandSchema = z.object({
  requestId: field.id(),
  id: field.id(),
}).openapi('ArchiveFamilyFeedbackTemplateCommand')

export const createFamilyFeedbackCampaignCommandSchema = z.object({
  requestId: field.id(),
  id: field.id().optional(),
  title: z.string().trim().min(1).max(200),
  academicYearId: field.id(),
  academicPeriodId: field.id().optional(),
  templateId: field.id(),
  classGroupIds: z.array(field.id()).min(1),
  opensAt: field.optionalDate(),
  closesAt: field.optionalDate(),
}).openapi('CreateFamilyFeedbackCampaignCommand')

export const updateFamilyFeedbackCampaignCommandSchema = z.object({
  requestId: field.id(),
  id: field.id(),
  title: z.string().trim().min(1).max(200).optional(),
  academicPeriodId: field.id().nullable().optional(),
  templateId: field.id().optional(),
  classGroupIds: z.array(field.id()).min(1).optional(),
  opensAt: field.nullableDate(),
  closesAt: field.nullableDate(),
}).openapi('UpdateFamilyFeedbackCampaignCommand')

export const familyFeedbackCampaignIdCommandSchema = z.object({
  requestId: field.id(),
  id: field.id(),
}).openapi('FamilyFeedbackCampaignIdCommand')

export const submitFamilyFeedbackResponseCommandSchema = z.object({
  requestId: field.id(),
  campaignId: field.id(),
  targetId: field.id(),
  studentId: field.id(),
  answers: familyFeedbackAnswersCommandSchema,
  comment: field.optionalString(),
}).openapi('SubmitFamilyFeedbackResponseCommand')

export const saveFamilyFeedbackThemeDraftCommandSchema = z.object({
  requestId: field.id(),
  campaignId: field.id(),
  targetId: field.id(),
  themeDraft: field.text(),
}).openapi('SaveFamilyFeedbackThemeDraftCommand')

export const requestTeacherCorrectionCommandSchema = requestTeacherCorrectionSchema.openapi('RequestTeacherCorrectionCommand')

export const reviseTeacherCorrectionCommandSchema = reviseTeacherCorrectionSchema.openapi('ReviseTeacherCorrectionCommand')

export const publishReportCommentCorrectionCommandSchema = decideTeacherCorrectionSchema.openapi('PublishReportCommentCorrectionCommand')
export const approveTeacherCorrectionCommandSchema = decideTeacherCorrectionSchema.openapi('ApproveTeacherCorrectionCommand')

export const rejectTeacherCorrectionCommandSchema = rejectTeacherCorrectionSchema.openapi('RejectTeacherCorrectionCommand')

export const withdrawTeacherCorrectionCommandSchema = decideTeacherCorrectionSchema.openapi('WithdrawTeacherCorrectionCommand')

export const saveTeacherLogbookCommandSchema = saveTeacherLogbookSchema.openapi('SaveTeacherLogbookCommand')

export const validateTeacherLogbookCommandSchema = validateTeacherLogbookSchema.openapi('ValidateTeacherLogbookCommand')

export const editTeacherIncidentCommandSchema = editTeacherIncidentSchema.openapi('EditTeacherIncidentCommand')

export const takeOverTeacherIncidentCommandSchema = takeOverTeacherIncidentSchema.openapi('TakeOverTeacherIncidentCommand')

export const appendIncidentFollowUpCommandSchema = appendIncidentFollowUpSchema.openapi('AppendIncidentFollowUpCommand')

export const saveTeacherAttendanceDraftCommandSchema = attendanceCallSchema.openapi('SaveTeacherAttendanceDraftCommand')

export const submitTeacherAttendanceCommandSchema = attendanceCallSchema.openapi('SubmitTeacherAttendanceCommand')

export const recordTeacherAttendanceArrivalCommandSchema = attendanceArrivalSchema.openapi('RecordTeacherAttendanceArrivalCommand')
export const recordTeacherAttendanceDepartureCommandSchema = attendanceArrivalSchema.openapi('RecordTeacherAttendanceDepartureCommand')

// Shared attendance call for staff and teachers: the call is named by its occurrence.
export const saveAttendanceDraftCommandSchema = attendanceCallCommandSchema.openapi('SaveAttendanceDraftCommand')
export const submitAttendanceCommandSchema = attendanceCallCommandSchema.openapi('SubmitAttendanceCommand')
export const recordAttendanceArrivalCommandSchema = attendanceArrivalSchema.openapi('RecordAttendanceArrivalCommand')
export const recordAttendanceDepartureCommandSchema = attendanceArrivalSchema.openapi('RecordAttendanceDepartureCommand')
export const correctAttendanceMarkCommandSchema = correctAttendanceMarkSchema.openapi('CorrectAttendanceMarkCommand')
export const updateAssessmentCommandSchema = updateAssessmentSchema.openapi('UpdateAssessmentCommand')
export const removeAssessmentCommandSchema = removeAssessmentSchema.openapi('RemoveAssessmentCommand')
export const updateIncidentCommandSchema = updateIncidentSchema.openapi('UpdateIncidentCommand')
export const removeIncidentCommandSchema = removeIncidentSchema.openapi('RemoveIncidentCommand')
export const removeDisciplinaryActionCommandSchema = removeDisciplinaryActionSchema.openapi('RemoveDisciplinaryActionCommand')
export const updateLessonSessionCommandSchema = updateLessonSessionSchema.openapi('UpdateLessonSessionCommand')

export const reviseAssessmentMarksCorrectionCommandSchema = reviseMarksCorrectionSchema.openapi('ReviseAssessmentMarksCorrectionCommand')

export const configureStaffPermissionScopeDefaultsCommandSchema = z.object({
  staffId: field.id(),
  academicYearId: field.id(),
  scopes: permissionScopeSelectionsSchema,
  previewOnly: z.boolean().optional(),
}).openapi('ConfigureStaffPermissionScopeDefaultsCommand')
export const removeStaffPermissionCommandSchema = z.object({ assignmentId: field.id() }).openapi('RemoveStaffPermissionCommand')

export const createTeacherSignatureUploadCommandSchema = z.object({
  attachmentId: z.string().trim().min(1).optional(),
  fileName: z.string().trim().min(1),
  mimeType: z.literal('image/png'),
  sizeBytes: z.number().int().positive().max(1_048_576),
}).strict().openapi('CreateTeacherSignatureUploadCommand')
export const completeTeacherSignatureUploadCommandSchema = z.object({ attachmentId: z.string().trim().min(1) }).strict().openapi('CompleteTeacherSignatureUploadCommand')
export const clearTeacherSignatureCommandSchema = z.object({ requestId: z.string().trim().min(1), attachmentId: z.string().trim().min(1) }).strict().openapi('ClearTeacherSignatureCommand')

export const configureGradeScaleCommandSchema = z.object({
  requestId: field.id(),
  id: field.id(),
  expectedRevision: z.number().int().nonnegative(),
  action: z.enum(['metadata', 'interval', 'remove-interval', 'convert', 'delete']),
  metadata: objectFromSchema(gradeScaleSchema).pick({ name: true, shortName: true, minScore: true, maxScore: true, decimalPlaces: true, roundingMode: true, description: true }).optional(),
  interval: coreGradeScaleRangeSchema.omit({ maxScore: true }).extend({ id: field.id() }).optional(),
  intervalId: field.id().optional(),
}).openapi('ConfigureGradeScaleCommand')

export const configureAcademicDisciplineCommandSchema = z.object({ id: field.id(), shortName: field.nullableText(), name: field.text(), isActive: z.boolean().optional() }).openapi('ConfigureAcademicDisciplineCommand')
export const configurePlacementStatusCommandSchema = z.object({ id: field.id(), shortName: field.nullableText(), name: field.text(), isActive: z.boolean().optional() }).openapi('ConfigurePlacementStatusCommand')
export const upsertStudentAcademicYearProfileCommandSchema = z.object({ studentId: field.id(), academicYearId: field.id(), placementStatusId: z.string().nullable().optional(), isRepeating: z.boolean().nullable().optional() }).openapi('UpsertStudentAcademicYearProfileCommand')
export const upsertTeacherAcademicYearProfileCommandSchema = z.object({ teacherId: field.id(), academicYearId: field.id(), disciplineIds: z.array(field.id()).optional(), declaredHours: z.number().finite().nonnegative().nullable().optional(), hoursPeriod: z.enum(['unspecified', 'week', 'month', 'term', 'academic_year', 'other']).optional(), hoursPeriodLabel: z.string().nullable().optional() }).openapi('UpsertTeacherAcademicYearProfileCommand')
export const removeStudentAcademicYearProfileCommandSchema = z.object({ id: field.id() }).openapi('RemoveStudentAcademicYearProfileCommand')
export const removeTeacherAcademicYearProfileCommandSchema = z.object({ id: field.id() }).openapi('RemoveTeacherAcademicYearProfileCommand')

export const getAutoBillingOptionsCommandSchema = z.object({}).openapi('GetAutoBillingOptionsCommand')
export const getFeeAutoBillingCommandSchema = z.object({ catalogServiceId: field.id() }).openapi('GetFeeAutoBillingCommand')
export const retryAutoBillingCommandSchema = z.object({ runId: field.id(), requestId: z.string().trim().min(1).max(200) }).openapi('RetryAutoBillingCommand')

export { configureReportModulesCommandSchema, configureReportSettingsCommandSchema } from './report-modules'

export const correctHumanIdentifierCommandSchema = z.object({ group: z.enum(['students', 'teachers', 'guardians', 'staff']), entityId: z.string().min(1), expectedIdentifier: z.string().nullable(), identifier: z.string().nullable(), requestId: z.string().min(1).max(200) }).openapi('CorrectHumanIdentifierCommand')
