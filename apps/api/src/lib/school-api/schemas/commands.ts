import { appendIncidentFollowUpSchema, assignTeacherSchema, attendanceArrivalSchema, attendanceCallCommandSchema, attendanceCallSchema, autoBillingSchema, gradeScaleRangeSchema as coreGradeScaleRangeSchema, correctAttendanceMarkSchema, decideMarksCorrectionSchema, decideTeacherCorrectionSchema, editTeacherIncidentSchema, gradeScaleSchema, IncidentInvolvementRole, PaymentMethod, rejectMarksCorrectionSchema, rejectTeacherCorrectionSchema, removeAnnouncementSchema, removeAnnouncementTargetSchema, removeAssessmentSchema, removeClassGroupSchema, removeDisciplinaryActionSchema, removeGuardianSchema, removeIncidentSchema, removeStaffAssignmentSchema, removeStaffMemberSchema, removeTeacherAssignmentSchema, removeTeacherSchema, requestMarksCorrectionSchema, requestTeacherCorrectionSchema, reviseMarksCorrectionSchema, reviseTeacherCorrectionSchema, saveTeacherLogbookSchema, schoolPhonePolicySchema, studentDisciplinaryActionSchema, takeOverTeacherIncidentSchema, updateAnnouncementSchema, updateAssessmentSchema, updateIncidentSchema, updateLessonSessionSchema, updateTeacherProfileSchema, updateTeacherStatusSchema, validateTeacherLogbookSchema } from '@edaya/core'
import { addStudentInvolvementInputSchema, addTargetInputSchema, adjustStudentChargeInputSchema, adjustStudentFeeInputSchema, applyDeliveryEventInputSchema, applyDisciplinaryActionInputSchema, applyStaffPermissionProfileInputSchema, archiveAcademicYearInputSchema, archiveFamilyFeedbackTemplateInputSchema, assignFeeToStudentInputSchema, assignResourceToClassInputSchema, assignResourceToLessonSessionInputSchema, assignStaffInputSchema, assignStaffToClassInputSchema, assignStaffToClassSubjectInputSchema, assignStaffToLessonSessionInputSchema, cancelLessonSessionInputSchema, cancelPaymentInputSchema, cancelServiceEnrollmentInputSchema, cancelStudentChargeInputSchema, cancelStudentFeeInputSchema, catalogServiceIdInputSchema, clearSchoolIssuanceAssetInputSchema, clearTeacherSignatureInputSchema, closeEnrollmentInputSchema, completeAssessmentInputSchema, completeProfilePhotoUploadInputSchema, completeSchoolIssuanceAssetUploadInputSchema, completeTeacherSignatureUploadInputSchema, configureAcademicDisciplineInputSchema, configureClassSubjectTimetableInputSchema, configureGradeScaleInputSchema, configureGradingInputSchema, configurePermissionProfileInputSchema, configurePlacementStatusInputSchema, configureStaffPermissionScopeDefaultsInputSchema, correctHumanIdentifierInputSchema, createAcademicPeriodInputSchema, createAcademicYearInputSchema, createAnnouncementInputSchema, createAssessmentInputSchema, createCalendarEventInputSchema, createClassGroupInputSchema, createFamilyFeedbackCampaignInputSchema, createFamilyFeedbackTemplateInputSchema, createFeeInputSchema, createProfilePhotoUploadInputSchema, createScheduleInputSchema, createSchoolIssuanceAssetUploadInputSchema, createStudentNoteInputSchema, createTeacherSignatureUploadInputSchema, disciplinaryActionConfigInputSchema, enrollStudentInputSchema, enrollStudentInServiceInputSchema, enrollStudentsInServiceInputSchema, EVENT_NOTIFICATION_TEMPLATE_KEYS, familyFeedbackCampaignIdInputSchema, generateReportCardResultInputSchema, getAutoBillingOptionsInputSchema, getFeeAutoBillingInputSchema, gradeLevelConfigInputSchema, graduateStudentInputSchema, linkActorSubjectInputSchema, linkGuardianToStudentInputSchema, listClassSubjectAssessmentResultsForPeriodInputSchema, markDeliveryReadInputSchema, materializeDeliveriesInputSchema, materializeOneTimeChargeInputSchema, materializeScheduleInputSchema, NOTIFICATION_TEMPLATE_KEYS, optionalCommandText, periodDefinitionConfigInputSchema, promoteStudentInputSchema, publishAcademicPeriodInputSchema, publishAcademicYearInputSchema, publishAnnouncementInputSchema, publishReportCardResultInputSchema, publishStudentPhotoInputSchema, recordAssessmentResultComplianceInputSchema, recordAssessmentResultInputSchema, recordAssessmentResultsInputSchema, recordAttendanceInputSchema, recordClassDailyAttendanceInputSchema, recordDailyAttendanceInputSchema, recordDeliveryInputSchema, recordIncidentInputSchema, recordLessonSessionAttendanceInputSchema, recordLessonSessionProgressInputSchema, recordProgressionDecisionInputSchema, refundAvailableBalanceInputSchema, registerAttachmentInputSchema, registerGuardianInputSchema, registerPushDeviceInputSchema, registerSchoolInputSchema, registerStaffMemberInputSchema, registerStudentInputSchema, registerTeacherInputSchema, relinkActorSubjectInputSchema, removeAttachmentInputSchema, removeResourceAssignmentInputSchema, removeStaffPermissionInputSchema, removeStaffPermissionProfileInputSchema, removeStudentAcademicYearProfileInputSchema, removeSubjectInputSchema, removeSubjectMatterInputSchema, removeTeacherAcademicYearProfileInputSchema, renderClassLogbookInputSchema, reorderStaffPermissionProfilesInputSchema, requestAttendanceJustificationInputSchema, requestDocumentIssuanceBatchInputSchema, requestDocumentIssuanceInputSchema, rescheduleOccurrenceInputSchema, resendAccountInvitationInputSchema, resolveIncidentInputSchema, resourceConfigInputSchema, retryAutoBillingInputSchema, retryDocumentIssuanceInputSchema, reverseAllocationInputSchema, reversePaymentInputSchema, reviewAttendanceJustificationInputSchema, reviewStudentPhotoInputSchema, revokeAccountInvitationInputSchema, saveFamilyFeedbackThemeDraftInputSchema, saveScheduleInputSchema, sendAccountInvitationInputSchema, setClassSubjectOfferedInputSchema, staffPermissionAssignmentConfigInputSchema, subjectCategoryConfigInputSchema, subjectConfigInputSchema, subjectMatterConfigInputSchema, submitAssessmentMarksInputSchema, submitFamilyFeedbackResponseInputSchema, submitStudentPhotoInputSchema, transferStudentInputSchema, unlinkActorSubjectInputSchema, unregisterPushDeviceInputSchema, updateClassGroupConfigurationInputSchema, updateFamilyFeedbackCampaignInputSchema, updateFamilyFeedbackTemplateInputSchema, updateGuardianProfileInputSchema, updateGuardianStudentLinkInputSchema, updateNotificationContactInputSchema, updateSchoolConfigurationInputSchema, updateStaffMemberProfileInputSchema, updateStaffMemberStatusInputSchema, updateStudentDisciplinaryActionStatusInputSchema, updateStudentNoteInputSchema, updateStudentProfileInputSchema, updateStudentStatusInputSchema, updateSubjectInputSchema, updateTeacherSelfProfileInputSchema, upsertStudentAcademicYearProfileInputSchema, upsertStudentHealthProfileInputSchema, upsertTeacherAcademicYearProfileInputSchema, voidDocumentIssuanceInputSchema, waiveStudentChargeInputSchema, withdrawStudentPhotoSubmissionInputSchema, writeHomeroomReportCommentInputSchema, writeReportCardSectionCommentsInputSchema } from '@edaya/service'
import { z } from '@hono/zod-openapi'
import { field, namedObjectSchema, objectFromSchema } from './helpers'

export const gradeLevelConfigCommandSchema = gradeLevelConfigInputSchema.openapi('GradeLevelConfigCommand')

export const periodDefinitionConfigCommandSchema = periodDefinitionConfigInputSchema.openapi('PeriodDefinitionConfigCommand')

export const resourceConfigCommandSchema = resourceConfigInputSchema.openapi('ResourceConfigCommand')

export const subjectConfigCommandSchema = subjectConfigInputSchema.openapi('SubjectConfigCommand')

export const subjectCategoryConfigCommandSchema = subjectCategoryConfigInputSchema.openapi('SubjectCategoryConfigCommand')

export const subjectMatterConfigCommandSchema = subjectMatterConfigInputSchema.openapi('SubjectMatterConfigCommand')

export const disciplinaryActionConfigCommandSchema = disciplinaryActionConfigInputSchema.openapi('DisciplinaryActionConfigCommand')

export const relinkActorSubjectCommandSchema = relinkActorSubjectInputSchema.openapi('RelinkActorSubjectCommand')

export const requestAttendanceJustificationCommandSchema = requestAttendanceJustificationInputSchema.openapi('RequestAttendanceJustificationCommand')

export const registerSchoolCommandSchema = registerSchoolInputSchema.openapi('RegisterSchoolCommand')

export const updateSchoolConfigurationCommandSchema = updateSchoolConfigurationInputSchema.openapi('UpdateSchoolConfigurationCommand')

export const createAcademicYearCommandSchema = createAcademicYearInputSchema.openapi('CreateAcademicYearCommand')

export const publishAcademicYearCommandSchema = publishAcademicYearInputSchema.openapi('PublishAcademicYearCommand')

export const archiveAcademicYearCommandSchema = archiveAcademicYearInputSchema.openapi('ArchiveAcademicYearCommand')

export const publishAcademicPeriodCommandSchema = publishAcademicPeriodInputSchema.openapi('PublishAcademicPeriodCommand')

export const createAcademicPeriodCommandSchema = createAcademicPeriodInputSchema.openapi('CreateAcademicPeriodCommand')

export const createClassGroupCommandSchema = createClassGroupInputSchema.openapi('CreateClassGroupCommand')

export const updateClassGroupConfigurationCommandSchema = updateClassGroupConfigurationInputSchema.openapi('UpdateClassGroupConfigurationCommand')

export const registerStaffMemberCommandSchema = registerStaffMemberInputSchema.openapi('RegisterStaffMemberCommand')

export const registerTeacherCommandSchema = registerTeacherInputSchema.openapi('RegisterTeacherCommand')

export const updateStaffMemberStatusCommandSchema = updateStaffMemberStatusInputSchema.openapi('UpdateStaffMemberStatusCommand')

export const updateTeacherSelfProfileCommandSchema = updateTeacherSelfProfileInputSchema.openapi('UpdateTeacherSelfProfileCommand')

export const updateStaffMemberProfileCommandSchema = updateStaffMemberProfileInputSchema.openapi('UpdateStaffMemberProfileCommand')

export const linkActorSubjectCommandSchema = linkActorSubjectInputSchema.openapi('LinkActorSubjectCommand')

export const unlinkActorSubjectCommandSchema = unlinkActorSubjectInputSchema.openapi('UnlinkActorSubjectCommand')

export const sendAccountInvitationCommandSchema = sendAccountInvitationInputSchema.openapi('SendAccountInvitationCommand')

export const resendAccountInvitationCommandSchema = resendAccountInvitationInputSchema.openapi('ResendAccountInvitationCommand')

export const revokeAccountInvitationCommandSchema = revokeAccountInvitationInputSchema.openapi('RevokeAccountInvitationCommand')

export const assignStaffToClassCommandSchema = assignStaffToClassInputSchema.openapi('AssignStaffToClassCommand')

export const assignStaffToClassSubjectCommandSchema = assignStaffToClassSubjectInputSchema.openapi('AssignStaffToClassSubjectCommand')

export const assignStaffToLessonSessionCommandSchema = assignStaffToLessonSessionInputSchema.openapi('AssignStaffToLessonSessionCommand')

export const staffPermissionAssignmentConfigCommandSchema = staffPermissionAssignmentConfigInputSchema.openapi('StaffPermissionAssignmentConfigCommand')

export const configurePermissionProfileCommandSchema = configurePermissionProfileInputSchema.openapi('ConfigurePermissionProfileCommand')

export const applyStaffPermissionProfileCommandSchema = applyStaffPermissionProfileInputSchema.openapi('ApplyStaffPermissionProfileCommand')

export const reorderStaffPermissionProfilesCommandSchema = reorderStaffPermissionProfilesInputSchema.openapi('ReorderStaffPermissionProfilesCommand')

export const removeStaffPermissionProfileCommandSchema = removeStaffPermissionProfileInputSchema.openapi('RemoveStaffPermissionProfileCommand')

export const assignResourceToClassCommandSchema = assignResourceToClassInputSchema.openapi('AssignResourceToClassCommand')

export const assignResourceToLessonSessionCommandSchema = assignResourceToLessonSessionInputSchema.openapi('AssignResourceToLessonSessionCommand')

export const removeResourceAssignmentCommandSchema = removeResourceAssignmentInputSchema.openapi('RemoveResourceAssignmentCommand')

export const registerAttachmentCommandSchema = registerAttachmentInputSchema.openapi('RegisterAttachmentCommand')

export const removeAttachmentCommandSchema = removeAttachmentInputSchema.openapi('RemoveAttachmentCommand')

export const registerStudentCommandSchema = registerStudentInputSchema.openapi('RegisterStudentCommand')

export const enrollStudentCommandSchema = enrollStudentInputSchema.openapi('EnrollStudentCommand')

export const closeEnrollmentCommandSchema = closeEnrollmentInputSchema.openapi('CloseEnrollmentCommand')

export const recordProgressionDecisionCommandSchema = recordProgressionDecisionInputSchema.openapi('RecordProgressionDecisionCommand')

export const promoteStudentCommandSchema = promoteStudentInputSchema.openapi('PromoteStudentCommand')

export const transferStudentCommandSchema = transferStudentInputSchema.openapi('TransferStudentCommand')

export const graduateStudentCommandSchema = graduateStudentInputSchema.openapi('GraduateStudentCommand')

export const registerGuardianCommandSchema = registerGuardianInputSchema.openapi('RegisterGuardianCommand')

export const updateStudentProfileCommandSchema = updateStudentProfileInputSchema.openapi('UpdateStudentProfileCommand')

export const updateStudentStatusCommandSchema = updateStudentStatusInputSchema.openapi('UpdateStudentStatusCommand')

export const upsertStudentHealthProfileCommandSchema = upsertStudentHealthProfileInputSchema.openapi('UpsertStudentHealthProfileCommand')

export const createStudentNoteCommandSchema = createStudentNoteInputSchema.openapi('CreateStudentNoteCommand')

export const updateStudentNoteCommandSchema = updateStudentNoteInputSchema.openapi('UpdateStudentNoteCommand')

export const updateGuardianProfileCommandSchema = updateGuardianProfileInputSchema.openapi('UpdateGuardianProfileCommand')

export const linkGuardianToStudentCommandSchema = linkGuardianToStudentInputSchema.openapi('LinkGuardianToStudentCommand')

export const updateGuardianStudentLinkCommandSchema = updateGuardianStudentLinkInputSchema.openapi('UpdateGuardianStudentLinkCommand')

export const removeSubjectMatterCommandSchema = removeSubjectMatterInputSchema.openapi('RemoveSubjectMatterCommand')

export const removeSubjectCommandSchema = removeSubjectInputSchema.openapi('RemoveSubjectCommand')

export const updateSubjectCommandSchema = updateSubjectInputSchema.openapi('UpdateSubjectCommand')

export const setClassSubjectOfferedCommandSchema = setClassSubjectOfferedInputSchema.openapi('SetClassSubjectOfferedCommand')

export const configureClassSubjectTimetableCommandSchema = configureClassSubjectTimetableInputSchema.openapi('ConfigureClassSubjectTimetableCommand')

export const recordLessonSessionProgressCommandSchema = recordLessonSessionProgressInputSchema.openapi('RecordLessonSessionProgressCommand')

export const createScheduleCommandSchema = createScheduleInputSchema.openapi('CreateScheduleCommand')

export const saveScheduleCommandSchema = saveScheduleInputSchema.openapi('SaveScheduleCommand')

export const materializeScheduleCommandSchema = materializeScheduleInputSchema.openapi('MaterializeScheduleCommand')

export const createCalendarEventCommandSchema = createCalendarEventInputSchema.openapi('CreateCalendarEventCommand')

export const cancelLessonSessionCommandSchema = cancelLessonSessionInputSchema.openapi('CancelLessonSessionCommand')

export const rescheduleOccurrenceCommandSchema = rescheduleOccurrenceInputSchema.openapi('RescheduleOccurrenceCommand')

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

export const recordAttendanceCommandSchema = recordAttendanceInputSchema.openapi('RecordAttendanceCommand')

export const recordDailyAttendanceCommandSchema = recordDailyAttendanceInputSchema.openapi('RecordDailyAttendanceCommand')

export const reviewAttendanceJustificationCommandSchema = reviewAttendanceJustificationInputSchema.openapi('ReviewAttendanceJustificationCommand')

export const recordLessonSessionAttendanceCommandSchema = recordLessonSessionAttendanceInputSchema.openapi('RecordLessonSessionAttendanceCommand')

export const recordClassDailyAttendanceCommandSchema = recordClassDailyAttendanceInputSchema.openapi('RecordClassDailyAttendanceCommand')

const gradeScaleRangeCommandSchema = objectFromSchema(coreGradeScaleRangeSchema)
  .openapi('GradeScaleRangeCommandValue')

export const configureGradingCommandSchema = configureGradingInputSchema.openapi('ConfigureGradingCommand')
export const retryGradingCommandSchema = configureGradingCommandSchema.pick({ requestId: true, gradeLevelId: true, academicYearId: true, expectedRevision: true }).openapi('RetryGradingCommand')

export const createGradeScaleCommandSchema = objectFromSchema(gradeScaleSchema)
  .extend({
    ranges: z.array(gradeScaleRangeCommandSchema).min(1),
  })
  .openapi('CreateGradeScaleCommand')

export const createAssessmentCommandSchema = createAssessmentInputSchema.openapi('CreateAssessmentCommand')

export const submitAssessmentMarksCommandSchema = submitAssessmentMarksInputSchema.openapi('SubmitAssessmentMarksCommand')
export const requestAssessmentMarksCorrectionCommandSchema = requestMarksCorrectionSchema.openapi('RequestAssessmentMarksCorrectionCommand')
export const approveAssessmentMarksCorrectionCommandSchema = decideMarksCorrectionSchema.openapi('ApproveAssessmentMarksCorrectionCommand')
export const rejectAssessmentMarksCorrectionCommandSchema = rejectMarksCorrectionSchema.openapi('RejectAssessmentMarksCorrectionCommand')
export const withdrawAssessmentMarksCorrectionCommandSchema = decideMarksCorrectionSchema.openapi('WithdrawAssessmentMarksCorrectionCommand')

export const completeAssessmentCommandSchema = completeAssessmentInputSchema.openapi('CompleteAssessmentCommand')

export const recordAssessmentResultCommandSchema = recordAssessmentResultInputSchema.openapi('RecordAssessmentResultCommand')

export const recordAssessmentResultsCommandSchema = recordAssessmentResultsInputSchema.openapi('RecordAssessmentResultsCommand')

export const recordAssessmentResultComplianceCommandSchema = recordAssessmentResultComplianceInputSchema.openapi('RecordAssessmentResultComplianceCommand')

export const generateReportCardResultCommandSchema = generateReportCardResultInputSchema.openapi('GenerateReportCardResultCommand')

export const writeHomeroomReportCommentCommandSchema = writeHomeroomReportCommentInputSchema.openapi('WriteHomeroomReportCommentCommand')

export const writeReportCardSectionCommentsCommandSchema = writeReportCardSectionCommentsInputSchema.openapi('WriteReportCardSectionCommentsCommand')

export const publishReportCardResultCommandSchema = publishReportCardResultInputSchema.openapi('PublishReportCardResultCommand')

export const renderClassLogbookCommandSchema = renderClassLogbookInputSchema.openapi('RenderClassLogbookCommand')

export const requestDocumentIssuanceCommandSchema = requestDocumentIssuanceInputSchema.openapi('RequestDocumentIssuanceCommand')

export const requestDocumentIssuanceBatchCommandSchema = requestDocumentIssuanceBatchInputSchema.openapi('RequestDocumentIssuanceBatchCommand')

export const retryDocumentIssuanceCommandSchema = retryDocumentIssuanceInputSchema.openapi('RetryDocumentIssuanceCommand')

export const correctDocumentIssuanceCommandSchema = requestDocumentIssuanceCommandSchema.extend({
  issuanceId: field.id(),
}).openapi('CorrectDocumentIssuanceCommand')

export const voidDocumentIssuanceCommandSchema = voidDocumentIssuanceInputSchema.openapi('VoidDocumentIssuanceCommand')

export const previewDocumentCommandSchema = requestDocumentIssuanceCommandSchema.openapi('PreviewDocumentCommand')

export const createSchoolIssuanceAssetUploadCommandSchema = createSchoolIssuanceAssetUploadInputSchema.openapi('CreateSchoolIssuanceAssetUploadCommand')

export const completeSchoolIssuanceAssetUploadCommandSchema = completeSchoolIssuanceAssetUploadInputSchema.openapi('CompleteSchoolIssuanceAssetUploadCommand')

export const clearSchoolIssuanceAssetCommandSchema = clearSchoolIssuanceAssetInputSchema.openapi('ClearSchoolIssuanceAssetCommand')

export const recordIncidentCommandSchema = recordIncidentInputSchema.openapi('RecordIncidentCommand')

export const addStudentInvolvementCommandSchema = addStudentInvolvementInputSchema.openapi('AddStudentInvolvementCommand')

export const applyDisciplinaryActionCommandSchema = applyDisciplinaryActionInputSchema.openapi('ApplyDisciplinaryActionCommand')

export const updateStudentDisciplinaryActionStatusCommandSchema = updateStudentDisciplinaryActionStatusInputSchema.openapi('UpdateStudentDisciplinaryActionStatusCommand')

export const resolveIncidentCommandSchema = resolveIncidentInputSchema.openapi('ResolveIncidentCommand')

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
  resolutionNotes: optionalCommandText(),
  involvedStudents: z.array(resolveIncidentInvolvementCommandSchema).min(1),
  sanctions: z.array(resolveIncidentSanctionCommandSchema).optional(),
}).openapi('ResolveIncidentWithOutcomesCommand')

export const createFeeCommandSchema = createFeeInputSchema.openapi('CreateFeeCommand')

export const assignFeeToStudentCommandSchema = assignFeeToStudentInputSchema.openapi('AssignFeeToStudentCommand')

export const cancelPaymentCommandSchema = cancelPaymentInputSchema.openapi('CancelPaymentCommand')

export const adjustStudentFeeCommandSchema = adjustStudentFeeInputSchema.openapi('AdjustStudentFeeCommand')

export const cancelStudentFeeCommandSchema = cancelStudentFeeInputSchema.openapi('CancelStudentFeeCommand')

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
  description: optionalCommandText(),
  category: optionalCommandText(),
  autoBilling: autoBillingSchema.optional(),
  defaultPrice: field.positiveNumber(),
  currency: field.text(),
  billingTerms: oneTimeBillingTermsCommandSchema,
  status: optionalCommandText(),
}).openapi('CreateCatalogServiceCommand')

export const updateCatalogServiceCommandSchema = z.object({
  requestId: z.string().trim().min(1).max(200),
  id: field.id(),
  name: optionalCommandText(),
  description: z.string().nullable().optional(),
  category: optionalCommandText(),
  autoBilling: autoBillingSchema.optional(),
  defaultPrice: field.optionalNumber(),
  billingTerms: oneTimeBillingTermsCommandSchema.optional(),
}).openapi('UpdateCatalogServiceCommand')

export const catalogServiceIdCommandSchema = catalogServiceIdInputSchema.openapi('CatalogServiceIdCommand')

export const enrollStudentInServiceCommandSchema = enrollStudentInServiceInputSchema.openapi('EnrollStudentInServiceCommand')

export const enrollStudentsInServiceCommandSchema = enrollStudentsInServiceInputSchema.openapi('EnrollStudentsInServiceCommand')

export const cancelServiceEnrollmentCommandSchema = cancelServiceEnrollmentInputSchema.openapi('CancelServiceEnrollmentCommand')

export const materializeOneTimeChargeCommandSchema = materializeOneTimeChargeInputSchema.openapi('MaterializeOneTimeChargeCommand')

export const adjustStudentChargeCommandSchema = adjustStudentChargeInputSchema.openapi('AdjustStudentChargeCommand')

export const waiveStudentChargeCommandSchema = waiveStudentChargeInputSchema.openapi('WaiveStudentChargeCommand')

export const cancelStudentChargeCommandSchema = cancelStudentChargeInputSchema.openapi('CancelStudentChargeCommand')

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
  reference: optionalCommandText(),
  notes: optionalCommandText(),
  allocation: allocationPlanCommandSchema.optional(),
}).openapi('RecordPaymentCommand')

export const reversePaymentCommandSchema = reversePaymentInputSchema.openapi('ReversePaymentCommand')

export const allocateAccountBalanceCommandSchema = z.object({
  id: field.id(),
  accountId: field.id(),
  allocation: allocationPlanCommandSchema,
}).openapi('AllocateAccountBalanceCommand')

export const reverseAllocationCommandSchema = reverseAllocationInputSchema.openapi('ReverseAllocationCommand')

export const refundAvailableBalanceCommandSchema = refundAvailableBalanceInputSchema.openapi('RefundAvailableBalanceCommand')

export const createProfilePhotoUploadCommandSchema = createProfilePhotoUploadInputSchema.openapi('CreateProfilePhotoUploadCommand')

export const completeProfilePhotoUploadCommandSchema = completeProfilePhotoUploadInputSchema.openapi('CompleteProfilePhotoUploadCommand')

export const submitStudentPhotoCommandSchema = submitStudentPhotoInputSchema.openapi('SubmitStudentPhotoCommand')

export const withdrawStudentPhotoSubmissionCommandSchema = withdrawStudentPhotoSubmissionInputSchema.openapi('WithdrawStudentPhotoSubmissionCommand')

export const reviewStudentPhotoCommandSchema = reviewStudentPhotoInputSchema.openapi('ReviewStudentPhotoCommand')

export const publishStudentPhotoCommandSchema = publishStudentPhotoInputSchema.openapi('PublishStudentPhotoCommand')

export const createAnnouncementCommandSchema = createAnnouncementInputSchema.openapi('CreateAnnouncementCommand')

export const addTargetCommandSchema = addTargetInputSchema.openapi('AddAnnouncementTargetCommand')

export const publishAnnouncementCommandSchema = publishAnnouncementInputSchema.openapi('PublishAnnouncementCommand')

export const recordDeliveryCommandSchema = recordDeliveryInputSchema.openapi('RecordMessageDeliveryCommand')

export const materializeDeliveriesCommandSchema = materializeDeliveriesInputSchema.openapi('MaterializeDeliveriesCommand')

export const applyDeliveryEventCommandSchema = applyDeliveryEventInputSchema.openapi('ApplyDeliveryEventCommand')

export const markDeliveryReadCommandSchema = markDeliveryReadInputSchema.openapi('MarkDeliveryReadCommand')

export const updateNotificationContactCommandSchema = updateNotificationContactInputSchema.openapi('UpdateNotificationContactCommand')

export const registerPushDeviceCommandSchema = registerPushDeviceInputSchema.openapi('RegisterPushDeviceCommand')

export const unregisterPushDeviceCommandSchema = unregisterPushDeviceInputSchema.openapi('UnregisterPushDeviceCommand')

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

export const listClassSubjectAssessmentResultsForPeriodCommandSchema = listClassSubjectAssessmentResultsForPeriodInputSchema.openapi('ListClassSubjectAssessmentResultsForPeriodCommand')

export const createFamilyFeedbackTemplateCommandSchema = createFamilyFeedbackTemplateInputSchema.openapi('CreateFamilyFeedbackTemplateCommand')

export const updateFamilyFeedbackTemplateCommandSchema = updateFamilyFeedbackTemplateInputSchema.openapi('UpdateFamilyFeedbackTemplateCommand')

export const archiveFamilyFeedbackTemplateCommandSchema = archiveFamilyFeedbackTemplateInputSchema.openapi('ArchiveFamilyFeedbackTemplateCommand')

export const createFamilyFeedbackCampaignCommandSchema = createFamilyFeedbackCampaignInputSchema.openapi('CreateFamilyFeedbackCampaignCommand')

export const updateFamilyFeedbackCampaignCommandSchema = updateFamilyFeedbackCampaignInputSchema.openapi('UpdateFamilyFeedbackCampaignCommand')

export const familyFeedbackCampaignIdCommandSchema = familyFeedbackCampaignIdInputSchema.openapi('FamilyFeedbackCampaignIdCommand')

export const submitFamilyFeedbackResponseCommandSchema = submitFamilyFeedbackResponseInputSchema.openapi('SubmitFamilyFeedbackResponseCommand')

export const saveFamilyFeedbackThemeDraftCommandSchema = saveFamilyFeedbackThemeDraftInputSchema.openapi('SaveFamilyFeedbackThemeDraftCommand')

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

export const configureStaffPermissionScopeDefaultsCommandSchema = configureStaffPermissionScopeDefaultsInputSchema.openapi('ConfigureStaffPermissionScopeDefaultsCommand')

export const removeStaffPermissionCommandSchema = removeStaffPermissionInputSchema.openapi('RemoveStaffPermissionCommand')

export const createTeacherSignatureUploadCommandSchema = createTeacherSignatureUploadInputSchema.openapi('CreateTeacherSignatureUploadCommand')

export const completeTeacherSignatureUploadCommandSchema = completeTeacherSignatureUploadInputSchema.openapi('CompleteTeacherSignatureUploadCommand')

export const clearTeacherSignatureCommandSchema = clearTeacherSignatureInputSchema.openapi('ClearTeacherSignatureCommand')

export const configureGradeScaleCommandSchema = configureGradeScaleInputSchema.openapi('ConfigureGradeScaleCommand')

export const configureAcademicDisciplineCommandSchema = configureAcademicDisciplineInputSchema.openapi('ConfigureAcademicDisciplineCommand')

export const configurePlacementStatusCommandSchema = configurePlacementStatusInputSchema.openapi('ConfigurePlacementStatusCommand')

export const upsertStudentAcademicYearProfileCommandSchema = upsertStudentAcademicYearProfileInputSchema.openapi('UpsertStudentAcademicYearProfileCommand')

export const upsertTeacherAcademicYearProfileCommandSchema = upsertTeacherAcademicYearProfileInputSchema.openapi('UpsertTeacherAcademicYearProfileCommand')

export const removeStudentAcademicYearProfileCommandSchema = removeStudentAcademicYearProfileInputSchema.openapi('RemoveStudentAcademicYearProfileCommand')

export const removeTeacherAcademicYearProfileCommandSchema = removeTeacherAcademicYearProfileInputSchema.openapi('RemoveTeacherAcademicYearProfileCommand')

export const getAutoBillingOptionsCommandSchema = getAutoBillingOptionsInputSchema.openapi('GetAutoBillingOptionsCommand')

export const getFeeAutoBillingCommandSchema = getFeeAutoBillingInputSchema.openapi('GetFeeAutoBillingCommand')

export const retryAutoBillingCommandSchema = retryAutoBillingInputSchema.openapi('RetryAutoBillingCommand')

export { configureReportModulesCommandSchema, configureReportSettingsCommandSchema } from './report-modules'

export const correctHumanIdentifierCommandSchema = correctHumanIdentifierInputSchema.openapi('CorrectHumanIdentifierCommand')

export const assignStaffCommandSchema = assignStaffInputSchema.openapi('AssignStaffCommand')
export const removeStaffAssignmentCommandSchema = removeStaffAssignmentSchema.openapi('RemoveStaffAssignmentCommand')
export const removeStaffMemberCommandSchema = removeStaffMemberSchema.openapi('RemoveStaffMemberCommand')
export const updateTeacherProfileCommandSchema = updateTeacherProfileSchema.openapi('UpdateTeacherProfileCommand')
export const updateTeacherStatusCommandSchema = updateTeacherStatusSchema.openapi('UpdateTeacherStatusCommand')
export const removeTeacherCommandSchema = removeTeacherSchema.openapi('RemoveTeacherCommand')
export const assignTeacherCommandSchema = assignTeacherSchema.openapi('AssignTeacherCommand')
export const removeTeacherAssignmentCommandSchema = removeTeacherAssignmentSchema.openapi('RemoveTeacherAssignmentCommand')
export const removeClassGroupCommandSchema = removeClassGroupSchema.openapi('RemoveClassGroupCommand')
export const removeGuardianCommandSchema = removeGuardianSchema.openapi('RemoveGuardianCommand')
export const updateAnnouncementCommandSchema = updateAnnouncementSchema.openapi('UpdateAnnouncementCommand')
export const removeAnnouncementCommandSchema = removeAnnouncementSchema.openapi('RemoveAnnouncementCommand')
export const removeAnnouncementTargetCommandSchema = removeAnnouncementTargetSchema.openapi('RemoveAnnouncementTargetCommand')
