import type { AccountInvitationRepository, Allocation, AssessmentDependenciesPort, AttachmentUploadStore, BaseRepositoryInterface, CoreEntityRepositories, DashboardProjectionPort, DocumentNumberSeries, FamilyFeedbackCampaign, FamilyFeedbackCampaignClass, FamilyFeedbackCommentReadAudit, FamilyFeedbackResponse, FamilyFeedbackSlot, FamilyFeedbackSnapshot, FamilyFeedbackTarget, FamilyFeedbackTemplate, FinanceProjectionPort, MarksCorrectionsPort, PlatformUserRepository, PrivateFileLifecycleStore, S2sClientRepository, SchoolNotificationTemplatesRepository, ServiceApiKeyRepository, StudentAccountEntry, TeacherCorrectionsPort } from '@edaya/core'
import type { CronJobSchedulePort } from './platform/cron-job-schedule'

export interface SchoolRepositories extends CoreEntityRepositories {
  readonly administration?: import('../capabilities/administration/ports').AdministrationStore
  readonly businessPreferences?: import('@edaya/core').BusinessPreferencesRepository
  readonly accountNotificationLocales?: import('@edaya/core').AccountNotificationLocaleRepository
  advanceOnboardingProgress: (schoolId: string, staffId: string, step?: number, completedAt?: Date) => Promise<boolean>
  readonly autoBilling: import('@edaya/core').AutoBillingPort
  readonly studentHistory: import('@edaya/core').StudentHistoryPort
  readonly deliveryInbox: import('@edaya/core').DeliveryInboxPort
  readonly guardianHome: import('@edaya/core').GuardianHomePort
  readonly teacherIncidents: import('@edaya/core').TeacherIncidentsPort
  readonly teacherLogbook: import('@edaya/core').TeacherLogbookPort
  readonly staffFeedbackOptions: import('@edaya/core').StaffFeedbackOptionsPort
  readonly guardianChildProfile: import('@edaya/core').GuardianChildProfilePort
  readonly classReportRoster: import('@edaya/core').ClassReportRosterPort
  readonly incidentLessonOptions: import('@edaya/core').IncidentLessonOptionsPort
  readonly staffFeedbackHistory: import('@edaya/core').StaffFeedbackHistoryPort
  readonly teacherFeedbackSummaries: import('@edaya/core').TeacherFeedbackSummariesPort
  readonly studentDirectory: import('@edaya/core').StudentDirectoryPort
  readonly financeProjections: FinanceProjectionPort
  readonly dashboardProjections: DashboardProjectionPort
  readonly conversations: import('@edaya/core').ConversationsPort
  readonly teacherCorrections: TeacherCorrectionsPort
  readonly marksCorrections: MarksCorrectionsPort
  readonly assessmentDependencies: AssessmentDependenciesPort
  readonly privateFiles: PrivateFileLifecycleStore
  readonly attachmentUploads: AttachmentUploadStore
  readonly cronJobSchedules: CronJobSchedulePort
  readonly serviceApiKeys: ServiceApiKeyRepository
  readonly platformUsers: PlatformUserRepository
  readonly s2sClients: S2sClientRepository
  readonly accountInvitations: AccountInvitationRepository
  readonly schoolNotificationTemplates: SchoolNotificationTemplatesRepository
  readonly allocations: BaseRepositoryInterface<Allocation>
  readonly studentAccountEntries: BaseRepositoryInterface<StudentAccountEntry>
  readonly documentNumberSeries: BaseRepositoryInterface<DocumentNumberSeries>
  readonly familyFeedbackTemplates: BaseRepositoryInterface<FamilyFeedbackTemplate>
  readonly familyFeedbackCampaigns: BaseRepositoryInterface<FamilyFeedbackCampaign>
  readonly familyFeedbackCampaignClasses: BaseRepositoryInterface<FamilyFeedbackCampaignClass>
  readonly familyFeedbackTargets: BaseRepositoryInterface<FamilyFeedbackTarget>
  readonly familyFeedbackSlots: BaseRepositoryInterface<FamilyFeedbackSlot>
  readonly familyFeedbackResponses: BaseRepositoryInterface<FamilyFeedbackResponse>
  readonly familyFeedbackSnapshots: BaseRepositoryInterface<FamilyFeedbackSnapshot>
  readonly familyFeedbackCommentReadAudit: BaseRepositoryInterface<FamilyFeedbackCommentReadAudit>
}
