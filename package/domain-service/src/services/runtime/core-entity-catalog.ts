import type { EntityConfigFactory, EntityConfigFactoryInput } from '../entities/entity-config'
import type { ServiceArgs } from '../service-args'
import type { CoreEntityKey, CoreEntityMap } from './core-entity-map'
import { withNotificationPostSaveHook } from '../../capabilities/notifications/notification-trigger-registry'
import { NotificationTemplateService } from '../../capabilities/notifications/templates/notification-template-service'
import { academicDisciplineConfig, placementStatusConfig, staffRoleConfig, studentAcademicYearProfileConfig, teacherAcademicYearProfileConfig } from '../../capabilities/students/entity-configs/intake-profiles'
import { studentSubjectEnrollmentConfig } from '../../capabilities/subject-enrollment/entity-configs/student-subject-enrollment'
import { academicPeriodConfig, academicYearConfig, accountInvitationConfig, announcementConfig, announcementTargetConfig, assessmentConfig, assessmentResultConfig, attachmentConfig, attendanceRecordConfig, attendanceSheetConfig, calendarEventConfig, catalogServiceConfig, classGroupConfig, classSubjectConfig, classSubjectMatterConfig, classSubjectProgressConfig, disciplinaryActionConfig, documentIssuanceConfig, gradeLevelConfig, gradeScaleConfig, guardianConfig, guardianStudentLinkConfig, incidentConfig, lessonSessionConfig, messageDeliveryConfig, paymentConfig, periodDefinitionConfig, reportCardResultConfig, reportModuleConfig, resourceAssignmentConfig, resourceConfig, scheduleConfig, schoolConfig, schoolNotificationTemplatesConfig, staffAssignmentConfig, staffManualPermissionAssignmentConfig, staffMemberConfig, staffPermissionAssignmentConfig, staffPermissionProfileBindingConfig, staffPermissionProfileConfig, staffPermissionScopeDefaultsConfig, studentChargeConfig, studentClassEnrollmentConfig, studentConfig, studentDisciplinaryActionConfig, studentHealthProfileConfig, studentIncidentInvolvementConfig, studentNoteConfig, studentPhotoSubmissionConfig, studentServiceEnrollmentConfig, studentYearAccountConfig, subjectCategoryConfig, subjectConfig, subjectMatterConfig, teacherAssignmentConfig, teacherConfig, teacherUnavailabilityConfig } from '../entities/config'
import { ManagedEntityService } from '../entities/managed-entity-service'
import { CORE_ENTITY_KEYS } from './core-entity-map'
import { withVisibleIdentification } from './visible-identification-guards'

export type CoreEntityConfigFactoryMap = {
  readonly [Key in CoreEntityKey]: EntityConfigFactory<CoreEntityMap[Key]>
}

export type CoreEntityServices = {
  readonly [Key in CoreEntityKey]: ManagedEntityService<CoreEntityMap[Key]>
}

export const CORE_ENTITY_CONFIG_FACTORIES: CoreEntityConfigFactoryMap = {
  academicDisciplines: academicDisciplineConfig,
  placementStatuses: placementStatusConfig,
  staffRoles: staffRoleConfig,
  studentAcademicYearProfiles: studentAcademicYearProfileConfig,
  teacherAcademicYearProfiles: teacherAcademicYearProfileConfig,

  schools: schoolConfig,
  academicYears: academicYearConfig,
  academicPeriods: academicPeriodConfig,
  periodDefinitions: periodDefinitionConfig,
  gradeLevels: gradeLevelConfig,
  staffMembers: staffMemberConfig,
  staffAssignments: staffAssignmentConfig,
  teachers: teacherConfig,
  teacherAssignments: teacherAssignmentConfig,
  teacherUnavailabilities: teacherUnavailabilityConfig,
  accountInvitations: accountInvitationConfig,
  staffPermissionAssignments: staffPermissionAssignmentConfig,
  staffPermissionProfiles: staffPermissionProfileConfig,
  staffPermissionScopeDefaults: staffPermissionScopeDefaultsConfig,
  staffManualPermissionAssignments: staffManualPermissionAssignmentConfig,
  staffPermissionProfileBindings: staffPermissionProfileBindingConfig,
  attachments: attachmentConfig,
  resources: resourceConfig,
  resourceAssignments: resourceAssignmentConfig,
  catalogServices: catalogServiceConfig,
  studentServiceEnrollments: studentServiceEnrollmentConfig,
  studentCharges: studentChargeConfig,
  studentYearAccounts: studentYearAccountConfig,
  payments: paymentConfig,
  schedules: scheduleConfig,
  lessonSessions: lessonSessionConfig,
  attendanceSheets: attendanceSheetConfig,
  calendarEvents: calendarEventConfig,
  attendance: attendanceRecordConfig,
  announcements: announcementConfig,
  announcementTargets: announcementTargetConfig,
  messageDeliveries: messageDeliveryConfig,
  schoolNotificationTemplates: schoolNotificationTemplatesConfig,
  subjects: subjectConfig,
  subjectCategories: subjectCategoryConfig,
  subjectMatters: subjectMatterConfig,
  classGroups: classGroupConfig,
  classSubjects: classSubjectConfig,
  classSubjectMatters: classSubjectMatterConfig,
  classSubjectProgress: classSubjectProgressConfig,
  assessments: assessmentConfig,
  assessmentResults: assessmentResultConfig,
  gradeScales: gradeScaleConfig,
  reportModules: reportModuleConfig,
  results: reportCardResultConfig,
  students: studentConfig,
  enrollments: studentClassEnrollmentConfig,
  subjectEnrollments: studentSubjectEnrollmentConfig,
  guardians: guardianConfig,
  guardianLinks: guardianStudentLinkConfig,
  studentNotes: studentNoteConfig,
  studentPhotoSubmissions: studentPhotoSubmissionConfig,
  studentHealthProfiles: studentHealthProfileConfig,
  studentDisciplinaryActions: studentDisciplinaryActionConfig,
  disciplinaryActions: disciplinaryActionConfig,
  studentIncidentInvolvements: studentIncidentInvolvementConfig,
  incidents: incidentConfig,
  documentIssuances: documentIssuanceConfig,
}

export function createCoreEntityServices(args: ServiceArgs): CoreEntityServices {
  const input: EntityConfigFactoryInput = {
    atomicExecution: args.atomicExecution,
    repositories: args.repositories,
    notificationGateway: args.notificationGateway,
    durableWork: args.durableWork,
    commandJournal: args.commandJournal,
  }
  const entries = CORE_ENTITY_KEYS.map(key => [
    key,
    createManagedEntityService(key, args, input),
  ] as const)

  return Object.fromEntries(entries) as CoreEntityServices
}

function createManagedEntityService<Key extends CoreEntityKey>(
  key: Key,
  args: ServiceArgs,
  input: EntityConfigFactoryInput,
): ManagedEntityService<CoreEntityMap[Key]> {
  const templateService = args.templateService ?? new NotificationTemplateService(args.repositories)
  const baseConfig = withVisibleIdentification(key, CORE_ENTITY_CONFIG_FACTORIES[key](input))
  if (['staffMembers', 'staffPermissionProfiles', 'staffPermissionAssignments', 'staffPermissionProfileBindings', 'staffManualPermissionAssignments', 'staffPermissionScopeDefaults'].includes(key))
    baseConfig.writeLockGroup = 'permission-state'
  if (['students', 'teachers', 'guardians', 'guardianLinks', 'subjects', 'subjectMatters', 'academicDisciplines', 'placementStatuses', 'staffRoles', 'studentAcademicYearProfiles', 'teacherAcademicYearProfiles', 'gradeLevels', 'academicYears', 'assessments', 'assessmentResults', 'results', 'enrollments', 'subjectEnrollments', 'classSubjects', 'classGroups', 'academicPeriods', 'reportModules', 'lessonSessions', 'attendance', 'attendanceSheets', 'classSubjectProgress', 'incidents', 'resourceAssignments', 'staffAssignments', 'teacherAssignments', 'teacherUnavailabilities', 'calendarEvents', 'periodDefinitions'].includes(key))
    baseConfig.writeLockGroup = 'academic-state'
  if (['catalogServices', 'studentServiceEnrollments', 'studentCharges', 'studentYearAccounts', 'payments'].includes(key))
    baseConfig.writeLockGroup = '0-finance-state'
  const config = withNotificationPostSaveHook(
    key,
    baseConfig,
    args.notificationGateway,
    templateService,
  )

  return new ManagedEntityService<CoreEntityMap[Key]>({
    actor: args.actor,
    repositories: args.repositories,
    config,
  })
}
