export type SchoolCommandKey
  = | 'manageStudentSubjectEnrollments'
    | 'startTeacherConversation'
    | 'startConversation'
    | 'configureAcademicDiscipline'
    | 'configurePlacementStatus'
    | 'upsertStudentAcademicYearProfile'
    | 'upsertTeacherAcademicYearProfile'
    | 'removeStudentAcademicYearProfile'
    | 'removeTeacherAcademicYearProfile'

    | 'replyConversation'
    | 'resolveConversation'
    | 'markConversationRead'
    | 'registerSchool'
    | 'updateSchoolConfiguration'
    | 'createAcademicYear'
    | 'publishAcademicYear'
    | 'archiveAcademicYear'
    | 'createAcademicPeriod'
    | 'publishAcademicPeriod'
    | 'configureGradeLevel'
    | 'configurePeriodDefinition'
    | 'configureResource'
    | 'createClassGroup'
    | 'removeClassGroup'
    | 'updateClassGroupConfiguration'
    | 'registerStaffMember'
    | 'registerTeacher'
    | 'updateStaffMemberStatus'
    | 'updateStaffMemberProfile'
    | 'removeStaffMember'
    | 'updateTeacherSelfProfile'
    | 'updateTeacherProfile'
    | 'updateTeacherStatus'
    | 'removeTeacher'
    | 'assignTeacher'
    | 'removeTeacherAssignment'
    | 'assignStaffToClass'
    | 'assignStaffToClassSubject'
    | 'assignStaffToLessonSession'
    | 'assignStaff'
    | 'removeStaffAssignment'
    | 'configureStaffPermissionScopeDefaults'
    | 'removeStaffPermission'
    | 'assignStaffPermission'
    | 'configurePermissionProfile'
    | 'applyStaffPermissionProfile'
    | 'reorderStaffPermissionProfiles'
    | 'removeStaffPermissionProfile'
    | 'assignResourceToClass'
    | 'assignResourceToLessonSession'
    | 'removeResourceAssignment'
    | 'registerAttachment'
    | 'removeAttachment'
    | 'linkActorSubject'
    | 'relinkActorSubject'
    | 'unlinkActorSubject'
    | 'sendAccountInvitation'
    | 'resendAccountInvitation'
    | 'revokeAccountInvitation'
    | 'configureSubject'
    | 'configureSubjectCategory'
    | 'configureSubjectMatter'
    | 'removeSubjectMatter'
    | 'removeSubject'
    | 'updateSubject'
    | 'setClassSubjectOffered'
    | 'configureClassSubjectTimetable'
    | 'recordLessonSessionProgress'
    | 'configureGrading'
    | 'retryGrading'
    | 'configureGradeScale'
    | 'configureReportModules'
    | 'createGradeScale'
    | 'configureReportSettings'
    | 'createAssessment'
    | 'updateAssessment'
    | 'removeAssessment'
    | 'submitAssessmentMarks'
    | 'saveAttendanceDraft'
    | 'submitAttendance'
    | 'recordAttendanceArrival'
    | 'recordAttendanceDeparture'
    | 'correctAttendanceMark'
    | 'saveTeacherAttendanceDraft'
    | 'submitTeacherAttendance'
    | 'recordTeacherAttendanceArrival'
    | 'recordTeacherAttendanceDeparture'
    | 'reviseAssessmentMarksCorrection'
    | 'requestTeacherCorrection'
    | 'reviseTeacherCorrection'
    | 'publishReportCommentCorrection'
    | 'approveTeacherCorrection'
    | 'rejectTeacherCorrection'
    | 'withdrawTeacherCorrection'
    | 'saveTeacherLogbook'
    | 'validateTeacherLogbook'
    | 'editTeacherIncident'
    | 'takeOverTeacherIncident'
    | 'appendIncidentFollowUp'
    | 'requestAssessmentMarksCorrection'
    | 'approveAssessmentMarksCorrection'
    | 'rejectAssessmentMarksCorrection'
    | 'withdrawAssessmentMarksCorrection'
    | 'completeAssessment'
    | 'recordAssessmentResults'
    | 'recordAssessmentResult'
    | 'recordAssessmentResultCompliance'
    | 'listClassSubjectAssessmentResultsForPeriod'
    | 'generateReportCardResult'
    | 'writeHomeroomReportComment'
    | 'writeReportCardSectionComments'
    | 'publishReportCardResult'
    | 'renderClassLogbook'
    | 'requestDocumentIssuance'
    | 'requestDocumentIssuanceBatch'
    | 'retryDocumentIssuance'
    | 'correctDocumentIssuance'
    | 'voidDocumentIssuance'
    | 'previewDocument'
    | 'createSchoolIssuanceAssetUpload'
    | 'completeSchoolIssuanceAssetUpload'
    | 'clearSchoolIssuanceAsset'
    | 'correctHumanIdentifier'
    | 'registerStudent'
    | 'enrollStudent'
    | 'linkGuardianToStudent'
    | 'registerGuardian'
    | 'promoteStudent'
    | 'transferStudent'
    | 'graduateStudent'
    | 'closeEnrollment'
    | 'recordProgressionDecision'
    | 'updateStudentProfile'
    | 'updateStudentStatus'
    | 'upsertStudentHealthProfile'
    | 'createStudentNote'
    | 'updateStudentNote'
    | 'updateGuardianProfile'
    | 'removeGuardian'
    | 'updateGuardianStudentLink'
    | 'createSchedule'
    | 'saveSchedule'
    | 'materializeSchedule'
    | 'createCalendarEvent'
    | 'cancelLessonSession'
    | 'updateLessonSession'
    | 'rescheduleOccurrence'
    | 'recordAttendance'
    | 'recordDailyAttendance'
    | 'recordLessonSessionAttendance'
    | 'recordClassDailyAttendance'
    | 'reviewAttendanceJustification'
    | 'requestAttendanceJustification'
    | 'generateClassGroupTimetable'
    | 'generateSchoolTimetable'
    | 'createAnnouncement'
    | 'updateAnnouncement'
    | 'removeAnnouncement'
    | 'removeAnnouncementTarget'
    | 'addTarget'
    | 'publishAnnouncement'
    | 'recordDelivery'
    | 'materializeDeliveries'
    | 'applyDeliveryEvent'
    | 'markDeliveryRead'
    | 'updateNotificationContact'
    | 'registerPushDevice'
    | 'unregisterPushDevice'
    | 'updateSchoolNotificationTemplates'
    | 'resetSchoolNotificationTemplates'
    | 'updateSchoolNotificationConfiguration'
    | 'recordIncident'
    | 'addStudentInvolvement'
    | 'configureDisciplinaryAction'
    | 'removeDisciplinaryAction'
    | 'updateIncident'
    | 'removeIncident'
    | 'applyDisciplinaryAction'
    | 'updateStudentDisciplinaryActionStatus'
    | 'resolveIncident'
    | 'resolveIncidentWithOutcomes'
    | 'createFee'
    | 'assignFeeToStudent'
    | 'recordPayment'
    | 'reversePayment'
    | 'cancelPayment'
    | 'adjustStudentFee'
    | 'cancelStudentFee'
    | 'getAutoBillingOptions'
    | 'getFeeAutoBilling'
    | 'retryAutoBilling'
    | 'createCatalogService'
    | 'updateCatalogService'
    | 'activateCatalogService'
    | 'archiveCatalogService'
    | 'enrollStudentInService'
    | 'enrollStudentsInService'
    | 'cancelServiceEnrollment'
    | 'materializeOneTimeCharge'
    | 'adjustStudentCharge'
    | 'waiveStudentCharge'
    | 'cancelStudentCharge'
    | 'allocateAccountBalance'
    | 'reverseAllocation'
    | 'refundAvailableBalance'
    | 'createTeacherSignatureUpload'
    | 'completeTeacherSignatureUpload'
    | 'clearTeacherSignature'
    | 'createProfilePhotoUpload'
    | 'completeProfilePhotoUpload'
    | 'submitStudentPhoto'
    | 'withdrawStudentPhotoSubmission'
    | 'reviewStudentPhoto'
    | 'publishStudentPhoto'
    | 'createFamilyFeedbackTemplate'
    | 'updateFamilyFeedbackTemplate'
    | 'archiveFamilyFeedbackTemplate'
    | 'createFamilyFeedbackCampaign'
    | 'updateFamilyFeedbackCampaign'
    | 'scheduleFamilyFeedbackCampaign'
    | 'openFamilyFeedbackCampaign'
    | 'closeFamilyFeedbackCampaign'
    | 'cancelFamilyFeedbackCampaign'
    | 'submitFamilyFeedbackResponse'
    | 'saveFamilyFeedbackThemeDraft'
    | 'publishFamilyFeedbackCampaign'
    | 'archiveFamilyFeedbackCampaign'

function defineSchoolCommandKeys<const Keys extends readonly SchoolCommandKey[]>(
  keys: Keys & (
    Exclude<SchoolCommandKey, Keys[number]> extends never
      ? unknown
      : readonly ['Missing school command keys', Exclude<SchoolCommandKey, Keys[number]>]
  ),
): Keys {
  return keys
}

export const SCHOOL_COMMAND_KEYS = defineSchoolCommandKeys([
  'manageStudentSubjectEnrollments',
  'configureAcademicDiscipline',
  'configurePlacementStatus',
  'upsertStudentAcademicYearProfile',
  'upsertTeacherAcademicYearProfile',
  'removeStudentAcademicYearProfile',
  'removeTeacherAcademicYearProfile',

  'startTeacherConversation',
  'startConversation',
  'replyConversation',
  'resolveConversation',
  'markConversationRead',
  'registerSchool',
  'updateSchoolConfiguration',
  'createAcademicYear',
  'publishAcademicYear',
  'archiveAcademicYear',
  'createAcademicPeriod',
  'publishAcademicPeriod',
  'configureGradeLevel',
  'configurePeriodDefinition',
  'configureResource',
  'createClassGroup',
  'removeClassGroup',
  'updateClassGroupConfiguration',
  'registerStaffMember',
  'registerTeacher',
  'updateStaffMemberStatus',
  'updateStaffMemberProfile',
  'removeStaffMember',
  'updateTeacherSelfProfile',
  'updateTeacherProfile',
  'updateTeacherStatus',
  'removeTeacher',
  'assignTeacher',
  'removeTeacherAssignment',
  'assignStaffToClass',
  'assignStaffToClassSubject',
  'assignStaffToLessonSession',
  'assignStaff',
  'removeStaffAssignment',
  'configureStaffPermissionScopeDefaults',
  'removeStaffPermission',
  'assignStaffPermission',
  'configurePermissionProfile',
  'applyStaffPermissionProfile',
  'reorderStaffPermissionProfiles',
  'removeStaffPermissionProfile',
  'assignResourceToClass',
  'assignResourceToLessonSession',
  'removeResourceAssignment',
  'registerAttachment',
  'removeAttachment',
  'linkActorSubject',
  'relinkActorSubject',
  'unlinkActorSubject',
  'sendAccountInvitation',
  'resendAccountInvitation',
  'revokeAccountInvitation',
  'configureSubject',
  'configureSubjectCategory',
  'configureSubjectMatter',
  'removeSubjectMatter',
  'removeSubject',
  'updateSubject',
  'setClassSubjectOffered',
  'configureClassSubjectTimetable',
  'recordLessonSessionProgress',
  'configureGrading',
  'retryGrading',
  'configureGradeScale',
  'configureReportModules',
  'createGradeScale',
  'configureReportSettings',
  'createAssessment',
  'updateAssessment',
  'removeAssessment',
  'submitAssessmentMarks',
  'saveAttendanceDraft',
  'submitAttendance',
  'recordAttendanceArrival',
  'recordAttendanceDeparture',
  'correctAttendanceMark',
  'saveTeacherAttendanceDraft',
  'submitTeacherAttendance',
  'recordTeacherAttendanceArrival',
  'recordTeacherAttendanceDeparture',
  'reviseAssessmentMarksCorrection',
  'requestTeacherCorrection',
  'reviseTeacherCorrection',
  'publishReportCommentCorrection',
  'approveTeacherCorrection',
  'rejectTeacherCorrection',
  'withdrawTeacherCorrection',
  'saveTeacherLogbook',
  'validateTeacherLogbook',
  'editTeacherIncident',
  'takeOverTeacherIncident',
  'appendIncidentFollowUp',
  'requestAssessmentMarksCorrection',
  'approveAssessmentMarksCorrection',
  'rejectAssessmentMarksCorrection',
  'withdrawAssessmentMarksCorrection',
  'completeAssessment',
  'recordAssessmentResults',
  'recordAssessmentResult',
  'recordAssessmentResultCompliance',
  'listClassSubjectAssessmentResultsForPeriod',
  'generateReportCardResult',
  'writeHomeroomReportComment',
  'writeReportCardSectionComments',
  'publishReportCardResult',
  'renderClassLogbook',
  'requestDocumentIssuance',
  'requestDocumentIssuanceBatch',
  'retryDocumentIssuance',
  'correctDocumentIssuance',
  'voidDocumentIssuance',
  'previewDocument',
  'createSchoolIssuanceAssetUpload',
  'completeSchoolIssuanceAssetUpload',
  'clearSchoolIssuanceAsset',
  'correctHumanIdentifier',
  'registerStudent',
  'enrollStudent',
  'linkGuardianToStudent',
  'registerGuardian',
  'promoteStudent',
  'transferStudent',
  'graduateStudent',
  'closeEnrollment',
  'recordProgressionDecision',
  'updateStudentProfile',
  'updateStudentStatus',
  'upsertStudentHealthProfile',
  'createStudentNote',
  'updateStudentNote',
  'updateGuardianProfile',
  'removeGuardian',
  'updateGuardianStudentLink',
  'createSchedule',
  'saveSchedule',
  'materializeSchedule',
  'createCalendarEvent',
  'cancelLessonSession',
  'updateLessonSession',
  'rescheduleOccurrence',
  'recordAttendance',
  'recordDailyAttendance',
  'recordLessonSessionAttendance',
  'recordClassDailyAttendance',
  'reviewAttendanceJustification',
  'requestAttendanceJustification',
  'generateClassGroupTimetable',
  'generateSchoolTimetable',
  'createAnnouncement',
  'updateAnnouncement',
  'removeAnnouncement',
  'removeAnnouncementTarget',
  'addTarget',
  'publishAnnouncement',
  'recordDelivery',
  'materializeDeliveries',
  'applyDeliveryEvent',
  'markDeliveryRead',
  'updateNotificationContact',
  'registerPushDevice',
  'unregisterPushDevice',
  'updateSchoolNotificationTemplates',
  'resetSchoolNotificationTemplates',
  'updateSchoolNotificationConfiguration',
  'recordIncident',
  'addStudentInvolvement',
  'configureDisciplinaryAction',
  'removeDisciplinaryAction',
  'updateIncident',
  'removeIncident',
  'applyDisciplinaryAction',
  'updateStudentDisciplinaryActionStatus',
  'resolveIncident',
  'resolveIncidentWithOutcomes',
  'createFee',
  'assignFeeToStudent',
  'recordPayment',
  'reversePayment',
  'cancelPayment',
  'adjustStudentFee',
  'cancelStudentFee',
  'getAutoBillingOptions',
  'getFeeAutoBilling',
  'retryAutoBilling',
  'createCatalogService',
  'updateCatalogService',
  'activateCatalogService',
  'archiveCatalogService',
  'enrollStudentInService',
  'enrollStudentsInService',
  'cancelServiceEnrollment',
  'materializeOneTimeCharge',
  'adjustStudentCharge',
  'waiveStudentCharge',
  'cancelStudentCharge',
  'allocateAccountBalance',
  'reverseAllocation',
  'refundAvailableBalance',
  'createTeacherSignatureUpload',
  'completeTeacherSignatureUpload',
  'clearTeacherSignature',
  'createProfilePhotoUpload',
  'completeProfilePhotoUpload',
  'submitStudentPhoto',
  'withdrawStudentPhotoSubmission',
  'reviewStudentPhoto',
  'publishStudentPhoto',
  'createFamilyFeedbackTemplate',
  'updateFamilyFeedbackTemplate',
  'archiveFamilyFeedbackTemplate',
  'createFamilyFeedbackCampaign',
  'updateFamilyFeedbackCampaign',
  'scheduleFamilyFeedbackCampaign',
  'openFamilyFeedbackCampaign',
  'closeFamilyFeedbackCampaign',
  'cancelFamilyFeedbackCampaign',
  'submitFamilyFeedbackResponse',
  'saveFamilyFeedbackThemeDraft',
  'publishFamilyFeedbackCampaign',
  'archiveFamilyFeedbackCampaign',
] as const)
