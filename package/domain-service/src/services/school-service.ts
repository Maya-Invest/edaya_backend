import type { StaffFeedbackHistoryFilter, StaffFeedbackHistoryInput, StaffFeedbackOptionsInput, TeacherIncidentDetailInput, TeacherIncidentsInput, TeacherLogbookInput } from '@edaya/core'
import type { MarksQueueInput } from '../capabilities/assessments/queries/marks-review'
import type { AppShellCounts, GetAppShellCountsInput } from '../capabilities/dashboard/queries/app-shell-counts'
import type { GetSchoolOverviewInput, SchoolOverview } from '../capabilities/dashboard/queries/school-overview'
import type { NotificationTemplatePreviewInput } from '../capabilities/notifications/notification-preview'
import type { SessionHistoryInput } from '../capabilities/scheduling/queries/session-history'
import type { ClassGroupTimetable, GetClassGroupTimetableInput, GetTeacherTimetableInput, TeacherTimetable } from '../capabilities/timetable/queries/timetable'
import type { ResolvedTimetableCell, ResolveTimetableSpaceInput } from '../capabilities/timetable/timetable-generation-workflow'
import type { SchoolCommandHandlerMap } from './commands/school-command-handlers'
import type { ServiceArgs } from './service-args'
import { AuthorizationError, AuthorizationErrorCode, requireActorSchoolId } from '@edaya/authorization'
import { ReportCardResultStatus, StudentPhotoSubmissionStatus } from '@edaya/core'
import { AcademicsServiceWorkflow } from '../capabilities/academics/academics-workflow'
import { readClassReportRoster } from '../capabilities/academics/queries/class-report-roster'
import { getGuardianAssessmentResult, getGuardianPeriodOverview, getGuardianPeriodResults, getGuardianSubjectMarks } from '../capabilities/academics/queries/guardian-period-results'
import { ReportConfigurationWorkflow } from '../capabilities/academics/report-configuration-workflow'
import { AccessControlServiceWorkflow } from '../capabilities/access-control/access-control-workflow'
import { AssessmentsServiceWorkflow } from '../capabilities/assessments/assessments-workflow'
import { getAssessmentEditorContext } from '../capabilities/assessments/queries/assessment-editor-context'
import { getAssessmentMarksReview, listAssessmentMarksReviews } from '../capabilities/assessments/queries/marks-review'
import { getTeacherSubjectPeriodSummary } from '../capabilities/assessments/queries/teacher-subject-period-summary'
import { AttendanceWorkflow } from '../capabilities/attendance/attendance-workflow'
import { LegacyStaffAttendanceMarks } from '../capabilities/attendance/legacy-staff-marks'
import { BehaviorServiceWorkflow } from '../capabilities/behavior/behavior-workflow'
import { readIncidentLessonOptions } from '../capabilities/behavior/queries/incident-lesson-options'
import { getTeacherIncidentDetail, getTeacherIncidents } from '../capabilities/behavior/queries/teacher-incidents'
import { CommunicationsServiceWorkflow } from '../capabilities/communications/communications-workflow'
import { ConversationsWorkflow } from '../capabilities/conversations/conversations-workflow'
import { TeacherCorrectionsWorkflow } from '../capabilities/corrections/teacher-corrections-workflow'
import { buildSchoolOverview } from '../capabilities/dashboard/queries/school-overview'
import { DocumentsServiceWorkflow } from '../capabilities/documents/documents-workflow'
import { FamilyFeedbackServiceWorkflow } from '../capabilities/family-feedback/family-feedback-workflow'
import { readStaffFeedbackOptions, readTeacherFeedbackSummaries } from '../capabilities/family-feedback/queries/family-feedback-lists'
import { exportStaffFeedbackHistory, readStaffFeedbackHistory } from '../capabilities/family-feedback/queries/staff-feedback-history'
import { FinanceServiceWorkflow } from '../capabilities/finance/finance-workflow'
import { getGuardianFeesSummary, getGuardianPaymentDetail, getGuardianSettlements } from '../capabilities/finance/queries/guardian-payment'

import { SchoolImportService } from '../capabilities/imports/import-service'
import { AccountInvitationServiceWorkflow } from '../capabilities/invitations/account-invitation-workflow'
import { NotificationInspectionWorkflow } from '../capabilities/notifications/notification-inspection-workflow'
import { NotificationPreviewWorkflow } from '../capabilities/notifications/notification-preview'
import { NotificationTemplatesServiceWorkflow } from '../capabilities/notifications/notification-templates-workflow'
import { getDeliveryInbox } from '../capabilities/notifications/queries/delivery-inbox'
import { getGuardianOccurrenceDetail } from '../capabilities/scheduling/queries/guardian-occurrence'
import { getStudentSessionHistory, getTeacherSessionHistory } from '../capabilities/scheduling/queries/session-history'
import { getTeacherLogbook } from '../capabilities/scheduling/queries/teacher-logbook'
import { SchedulingServiceWorkflow } from '../capabilities/scheduling/scheduling-workflow'
import { SetupServiceWorkflow } from '../capabilities/setup/setup-workflow'
import { readGuardianChildPhoto, readGuardianPapers } from '../capabilities/students/queries/guardian-child-profile'
import { readGuardianChoices, readGuardianHighlights } from '../capabilities/students/queries/guardian-home'
import { readClassRosterMemberIds, readStudentDirectory, revalidateStudentDirectory } from '../capabilities/students/queries/student-directory'
import { getStudentAttendanceHistory, getStudentGradeHistory } from '../capabilities/students/queries/student-history'
import { StudentServiceWorkflow } from '../capabilities/students/student-workflow'
import { getClassSubjectRoster, getStudentSubjectEnrollments, getStudentTimetable } from '../capabilities/subject-enrollment/queries/subject-enrollment'
import { buildClassGroupTimetable, buildTeacherTimetable } from '../capabilities/timetable/queries/timetable'
import { resolveTimetableSpace, TimetableGenerationServiceWorkflow } from '../capabilities/timetable/timetable-generation-workflow'
import { BaseSchoolService } from './base-school-service'
import { createSchoolCommandHandlers } from './commands/school-command-handlers'

export class SchoolService {
  private readonly importArgs: Pick<ServiceArgs, 'importPersistence' | 'importFormat' | 'durableWork'>
  get imports(): SchoolImportService {
    if (!this.importArgs.importPersistence || !this.importArgs.importFormat)
      throw new Error('Import adapters are not configured')
    return new SchoolImportService(this, this.importArgs.importPersistence, this.importArgs.importFormat, this.importArgs.durableWork)
  }

  readonly baseService: BaseSchoolService
  private readonly workflows = new Map<string, unknown>()
  private commandHandlers?: SchoolCommandHandlerMap

  constructor(args: ServiceArgs) {
    this.importArgs = args
    this.baseService = new BaseSchoolService(args)
  }

  /** Workflows are built on first use, so a request pays only for the use cases it calls. */
  private workflow<T>(key: string, create: (base: BaseSchoolService) => T): T {
    let instance = this.workflows.get(key) as T | undefined
    if (instance === undefined) {
      instance = create(this.baseService)
      this.workflows.set(key, instance)
    }
    return instance
  }

  get academicsWorkflow(): AcademicsServiceWorkflow { return this.workflow('academicsWorkflow', base => new AcademicsServiceWorkflow(base)) }
  get financeWorkflow(): FinanceServiceWorkflow { return this.workflow('financeWorkflow', base => new FinanceServiceWorkflow(base)) }
  get assessmentsWorkflow(): AssessmentsServiceWorkflow { return this.workflow('assessmentsWorkflow', base => new AssessmentsServiceWorkflow(base)) }
  get studentWorkflow(): StudentServiceWorkflow { return this.workflow('studentWorkflow', base => new StudentServiceWorkflow(base)) }
  get schedulingWorkflow(): SchedulingServiceWorkflow { return this.workflow('schedulingWorkflow', base => new SchedulingServiceWorkflow(base)) }
  get timetableGenerationWorkflow(): TimetableGenerationServiceWorkflow { return this.workflow('timetableGenerationWorkflow', base => new TimetableGenerationServiceWorkflow(base)) }
  get setupWorkflow(): SetupServiceWorkflow { return this.workflow('setupWorkflow', base => new SetupServiceWorkflow(base)) }
  get communicationsWorkflow(): CommunicationsServiceWorkflow { return this.workflow('communicationsWorkflow', base => new CommunicationsServiceWorkflow(base)) }
  get behaviorWorkflow(): BehaviorServiceWorkflow { return this.workflow('behaviorWorkflow', base => new BehaviorServiceWorkflow(base)) }
  get accessControlWorkflow(): AccessControlServiceWorkflow { return this.workflow('accessControlWorkflow', base => new AccessControlServiceWorkflow(base)) }
  get accountInvitationWorkflow(): AccountInvitationServiceWorkflow { return this.workflow('accountInvitationWorkflow', base => new AccountInvitationServiceWorkflow(base)) }
  get notificationTemplatesWorkflow(): NotificationTemplatesServiceWorkflow { return this.workflow('notificationTemplatesWorkflow', base => new NotificationTemplatesServiceWorkflow(base)) }
  get documentsWorkflow(): DocumentsServiceWorkflow { return this.workflow('documentsWorkflow', base => new DocumentsServiceWorkflow(base)) }
  get familyFeedbackWorkflow(): FamilyFeedbackServiceWorkflow { return this.workflow('familyFeedbackWorkflow', base => new FamilyFeedbackServiceWorkflow(base)) }
  get teacherCorrectionsWorkflow(): TeacherCorrectionsWorkflow { return this.workflow('teacherCorrectionsWorkflow', base => new TeacherCorrectionsWorkflow(base)) }
  get attendanceWorkflow(): AttendanceWorkflow { return this.workflow('attendanceWorkflow', base => new AttendanceWorkflow(base)) }
  get legacyStaffAttendanceWorkflow(): LegacyStaffAttendanceMarks { return this.workflow('legacyStaffAttendanceWorkflow', base => new LegacyStaffAttendanceMarks(base)) }
  get conversationsWorkflow(): ConversationsWorkflow { return this.workflow('conversationsWorkflow', base => new ConversationsWorkflow(base)) }

  /** Command handlers resolve their workflow when invoked, not when the map is built. */
  get commands(): SchoolCommandHandlerMap {
    this.commandHandlers ??= createSchoolCommandHandlers(lazyWorkflowHandlers(this))
    return this.commandHandlers
  }

  getReportConfiguration(input: Parameters<ReportConfigurationWorkflow['read']>[0]) { return new ReportConfigurationWorkflow(this.baseService).read(input) }

  getStudentSubjectEnrollments(input: Parameters<typeof getStudentSubjectEnrollments>[1]) { return getStudentSubjectEnrollments(this.baseService, input) }
  getClassSubjectRoster(input: Parameters<typeof getClassSubjectRoster>[1]) { return getClassSubjectRoster(this.baseService, input) }
  getStudentTimetable(input: Parameters<typeof getStudentTimetable>[1]) { return getStudentTimetable(this.baseService, input) }

  listTeacherGuardianRecipients(input: Parameters<ConversationsWorkflow['guardianRecipients']>[0]) { return this.conversationsWorkflow.guardianRecipients(input) }
  listConversationRecipients(input: Parameters<ConversationsWorkflow['recipients']>[0]) { return this.conversationsWorkflow.recipients(input) }
  getStudentAttendanceHistory(input: Parameters<typeof getStudentAttendanceHistory>[1]) { return getStudentAttendanceHistory(this.baseService, input) }
  getStudentGradeHistory(input: Parameters<typeof getStudentGradeHistory>[1]) { return getStudentGradeHistory(this.baseService, input) }
  getDeliveryInbox(input: Parameters<typeof getDeliveryInbox>[1]) { return getDeliveryInbox(this.baseService, input) }
  getUnreadConversationCount() { return this.conversationsWorkflow.unreadCount() }
  getUnresolvedConversationCount() { return this.conversationsWorkflow.unresolvedCount() }
  listConversations(input: Parameters<ConversationsWorkflow['list']>[0]) { return this.conversationsWorkflow.list(input) }
  getConversation(input: Parameters<ConversationsWorkflow['detail']>[0]) { return this.conversationsWorkflow.detail(input) }

  getAttendanceCall(input: Parameters<AttendanceWorkflow['getCall']>[0]) { return this.attendanceWorkflow.getCall(input) }
  /** @deprecated Use `getAttendanceCall`. */
  getTeacherAttendanceCall(input: Parameters<AttendanceWorkflow['getLegacyCall']>[0]) { return this.attendanceWorkflow.getLegacyCall(input) }
  /** @deprecated `getAttendanceCall` returns `submitted` for any occurrence. */
  getTeacherDailyAttendanceStatus(input: Parameters<AttendanceWorkflow['getDailyStatus']>[0]) { return this.attendanceWorkflow.getDailyStatus(input) }
  async getTeacherWorkflowState(input: Parameters<TeacherCorrectionsWorkflow['getWorkflowState']>[0]) { return this.teacherCorrectionsWorkflow.getWorkflowState(input) }
  async listTeacherCorrections(input: Parameters<TeacherCorrectionsWorkflow['list']>[0]) { return this.teacherCorrectionsWorkflow.list(input) }
  async getTeacherCorrection(input: { correctionId: string }) { return this.teacherCorrectionsWorkflow.detail(input) }

  async getGuardianAssessmentResult(input: { studentId: string, assessmentId: string }) { return getGuardianAssessmentResult(this.baseService, input) }
  getGuardianPeriodOverview(input: Parameters<typeof getGuardianPeriodOverview>[1]) { return getGuardianPeriodOverview(this.baseService, input) }
  getGuardianSubjectMarks(input: Parameters<typeof getGuardianSubjectMarks>[1]) { return getGuardianSubjectMarks(this.baseService, input) }
  async getGuardianPeriodResults(input: { studentId: string, periodId: string }) { return getGuardianPeriodResults(this.baseService, input) }

  async getTeacherSubjectPeriodSummary(input: { classSubjectId: string, periodId: string }) { return this.baseService.atomicExecution.execute(() => getTeacherSubjectPeriodSummary(this.baseService, input), { readSnapshot: true }) }

  async getAssessmentEditorContext(input: { classGroupId: string, periodId: string }) { return getAssessmentEditorContext(this.baseService, input) }

  async getAssessmentMarksReview(input: { assessmentId: string }) { return getAssessmentMarksReview(this.baseService, input) }
  async listAssessmentMarksReviews(input: MarksQueueInput) { return listAssessmentMarksReviews(this.baseService, input) }

  async getOverdueFeeCount(schoolId: string): Promise<number> {
    this.checkActorSchool(schoolId)
    return this.financeWorkflow.countOverdueCharges()
  }

  getStudentFinanceSummary(input: { studentId: string, academicYearId: string }) {
    return this.financeWorkflow.getStudentFinanceSummary(input)
  }

  getAccountStatement(input: { accountId: string }) {
    return this.financeWorkflow.getAccountStatement(input)
  }

  getSchoolFinanceAging(input: { schoolId: string, academicYearId?: string }) {
    this.checkActorSchool(input.schoolId)
    return this.financeWorkflow.getSchoolFinanceAging(input)
  }

  getFinanceOverview(input: Parameters<FinanceServiceWorkflow['getFinanceOverview']>[0]) { return this.financeWorkflow.getFinanceOverview(input) }

  getFeeFinanceOverview(input: Parameters<FinanceServiceWorkflow['getFeeFinanceOverview']>[0]) { return this.financeWorkflow.getFeeFinanceOverview(input) }

  getFinanceBillingPage(input: Parameters<FinanceServiceWorkflow['getFinanceBillingPage']>[0]) { return this.financeWorkflow.getFinanceBillingPage(input) }

  getFinancePaymentsPage(input: Parameters<FinanceServiceWorkflow['getFinancePaymentsPage']>[0]) { return this.financeWorkflow.getFinancePaymentsPage(input) }

  getFinanceBillingDetail(input: Parameters<FinanceServiceWorkflow['getFinanceBillingDetail']>[0]) { return this.financeWorkflow.getFinanceBillingDetail(input) }

  getFinanceReconciliation(input: { schoolId: string, academicYearId?: string }) {
    this.checkActorSchool(input.schoolId)
    return this.financeWorkflow.getFinanceReconciliation(input)
  }

  previewAccountAllocation(input: { accountId: string, allocation: import('../capabilities/finance/finance-workflow').AllocationPlan }) {
    return this.financeWorkflow.previewAccountAllocation(input)
  }

  getRelatedFamilyFinanceOverview(input: { academicYearId: string }) {
    return this.financeWorkflow.getRelatedFamilyFinanceOverview(input)
  }

  getStudentAccountStatement(input: { studentId: string, academicYearId: string, currency?: string }) {
    return this.financeWorkflow.getStudentAccountStatement(input)
  }

  listOpenDueCharges(input: { schoolId: string, academicYearId?: string }) {
    this.checkActorSchool(input.schoolId)
    return this.financeWorkflow.listOpenDueCharges(input)
  }

  getPaymentSettlementHistory(input: { accountId: string }) {
    return this.financeWorkflow.getPaymentSettlementHistory(input)
  }

  getGuardianOccurrenceDetail(input: Parameters<typeof getGuardianOccurrenceDetail>[1]) { return getGuardianOccurrenceDetail(this.baseService, input) }

  getGuardianFeesSummary(input: Parameters<typeof getGuardianFeesSummary>[1]) { return getGuardianFeesSummary(this.baseService, input) }
  getGuardianSettlements(input: Parameters<typeof getGuardianSettlements>[1]) { return getGuardianSettlements(this.baseService, input) }

  getGuardianPaymentDetail(input: Parameters<typeof getGuardianPaymentDetail>[1]) {
    return getGuardianPaymentDetail(this.baseService, input)
  }

  listDocumentTemplates() {
    return this.documentsWorkflow.listDocumentTemplates()
  }

  listDocumentIssuances(input: Parameters<DocumentsServiceWorkflow['listDocumentIssuances']>[0]) {
    return this.documentsWorkflow.listDocumentIssuances(input)
  }

  getDocumentIssuance(input: { id: string }) {
    return this.documentsWorkflow.getDocumentIssuance(input)
  }

  grantDocumentDownload(input: { id: string }) {
    return this.documentsWorkflow.grantDocumentDownload(input)
  }

  grantDocumentBundleDownload(input: Parameters<DocumentsServiceWorkflow['grantDocumentBundleDownload']>[0]) {
    return this.documentsWorkflow.grantDocumentBundleDownload(input)
  }

  getTeacherIncidents(input: TeacherIncidentsInput) { return getTeacherIncidents(this.baseService, input) }
  getTeacherIncidentDetail(input: TeacherIncidentDetailInput) { return getTeacherIncidentDetail(this.baseService, this.teacherCorrectionsWorkflow, input) }
  getTeacherLogbook(input: TeacherLogbookInput) { return getTeacherLogbook(this.baseService, input) }

  getGuardianChildPhoto(input: Parameters<typeof readGuardianChildPhoto>[1]) {
    return readGuardianChildPhoto(this.baseService, input)
  }

  getGuardianPapers(input: Parameters<typeof readGuardianPapers>[1]) {
    return readGuardianPapers(this.baseService, input)
  }

  getClassReportRoster(input: Parameters<typeof readClassReportRoster>[1]) {
    return readClassReportRoster(this.baseService, input)
  }

  getIncidentLessonOptions(input: Parameters<typeof readIncidentLessonOptions>[1]) {
    return readIncidentLessonOptions(this.baseService, input)
  }

  getStaffFeedbackHistory(input: StaffFeedbackHistoryInput) {
    return readStaffFeedbackHistory(this.baseService, input)
  }

  getStaffFeedbackHistoryExport(input: StaffFeedbackHistoryFilter) {
    return exportStaffFeedbackHistory(this.baseService, input)
  }

  getStaffFeedbackOptions(input: StaffFeedbackOptionsInput) {
    return readStaffFeedbackOptions(this.baseService, input)
  }

  getStaffFeedbackCampaigns(input: Parameters<FamilyFeedbackServiceWorkflow['getStaffFeedbackCampaigns']>[0]) {
    return this.familyFeedbackWorkflow.getStaffFeedbackCampaigns(input)
  }

  getStaffFeedbackTeacherTargets(input: { teacherId: string, academicYearId?: string }) {
    return this.familyFeedbackWorkflow.getStaffFeedbackTeacherTargets(input)
  }

  listFamilyFeedbackTemplates(input: { includeArchived?: boolean } = {}) {
    return this.familyFeedbackWorkflow.listFamilyFeedbackTemplates(input)
  }

  getFamilyFeedbackTemplate(input: { id: string }) {
    return this.familyFeedbackWorkflow.getFamilyFeedbackTemplate(input)
  }

  listFamilyFeedbackCampaigns(input: Parameters<FamilyFeedbackServiceWorkflow['listFamilyFeedbackCampaigns']>[0] = {}) {
    return this.familyFeedbackWorkflow.listFamilyFeedbackCampaigns(input)
  }

  getFamilyFeedbackCampaign(input: { id: string }) {
    return this.familyFeedbackWorkflow.getFamilyFeedbackCampaign(input)
  }

  previewFamilyFeedbackAudience(input: Parameters<FamilyFeedbackServiceWorkflow['previewFamilyFeedbackAudience']>[0]) {
    return this.familyFeedbackWorkflow.previewFamilyFeedbackAudience(input)
  }

  listGuardianFamilyFeedbackCampaigns(input: { studentId?: string } = {}) {
    return this.familyFeedbackWorkflow.listGuardianFamilyFeedbackCampaigns(input)
  }

  getGuardianFamilyFeedbackQuestionnaire(input: Parameters<FamilyFeedbackServiceWorkflow['getGuardianFamilyFeedbackQuestionnaire']>[0]) {
    return this.familyFeedbackWorkflow.getGuardianFamilyFeedbackQuestionnaire(input)
  }

  listFamilyFeedbackComments(input: { campaignId: string, targetId: string }) {
    return this.familyFeedbackWorkflow.listFamilyFeedbackComments(input)
  }

  getFamilyFeedbackAggregateReview(input: { campaignId: string, targetId?: string }) {
    return this.familyFeedbackWorkflow.getFamilyFeedbackAggregateReview(input)
  }

  listTeacherFamilyFeedbackResults(input: { academicYearId?: string } = {}) {
    return this.familyFeedbackWorkflow.listTeacherFamilyFeedbackResults(input)
  }

  getTeacherFamilyFeedbackResult(input: { targetId: string }) {
    return this.familyFeedbackWorkflow.getTeacherFamilyFeedbackResult(input)
  }

  get notificationPreviewWorkflow(): NotificationPreviewWorkflow { return new NotificationPreviewWorkflow(this.baseService) }
  getSchoolNotificationConfiguration() { return this.notificationPreviewWorkflow.getSchoolNotificationConfiguration() }
  getNotificationTemplatePreview(input: NotificationTemplatePreviewInput) { return this.notificationPreviewWorkflow.getNotificationTemplatePreview(input) }
  get notificationInspectionWorkflow(): NotificationInspectionWorkflow { return new NotificationInspectionWorkflow(this.baseService) }
  listNotificationDeliveries(input: Parameters<NotificationInspectionWorkflow['list']>[0] = {}) { return this.notificationInspectionWorkflow.list(input) }
  getNotificationDeliveryInspection(input: { deliveryId: string }) { return this.notificationInspectionWorkflow.detail(input) }

  reconcileStudentYearAccount(input: { accountId: string }) {
    return this.financeWorkflow.reconcileStudentYearAccount(input)
  }

  reconcileSchoolFinance(input: { schoolId: string, academicYearId?: string }) {
    this.checkActorSchool(input.schoolId)
    return this.financeWorkflow.reconcileSchoolFinance(input)
  }

  async getPublishedReportCardCount(schoolId: string): Promise<number> {
    this.checkActorSchool(schoolId)
    const scope = await this.baseService.access.reportCards.readScope()
    return this.baseService.repositories.results.forAccess(scope).count({ status: ReportCardResultStatus.Published })
  }

  getGuardianHighlights(input: import('@edaya/core').GuardianHighlightsInput) { return readGuardianHighlights(this.baseService, input) }
  getGuardianChildChoices() { return readGuardianChoices(this.baseService) }
  getTeacherFeedbackSummaries(input: import('@edaya/core').TeacherFeedbackSelection) { return readTeacherFeedbackSummaries(this.baseService, input) }

  async revalidateStudentDirectory(input: import('@edaya/core').StudentDirectoryInput, ifNoneMatch?: string) {
    return revalidateStudentDirectory(this.baseService, input, ifNoneMatch)
  }

  async getClassRosterMemberIds(input: import('@edaya/core').ClassRosterMembersInput) {
    return readClassRosterMemberIds(this.baseService, input)
  }

  async getStudentDirectory(input: import('@edaya/core').StudentDirectoryInput) {
    return readStudentDirectory(this.baseService, input)
  }

  async getSchoolOverview(input: GetSchoolOverviewInput): Promise<SchoolOverview> {
    this.checkActorSchool(input.schoolId)
    await this.baseService.access.overview.assertContext(input)
    let pendingStudentPhotoCount = 0
    try {
      pendingStudentPhotoCount = await this.baseService.entities.studentPhotoSubmissions.count({
        status: StudentPhotoSubmissionStatus.Pending,
      })
    }
    catch (error) {
      if (!(error instanceof AuthorizationError))
        throw error
    }
    return buildSchoolOverview(this.baseService.repositories.dashboardProjections, await this.baseService.access.overview.scopes(), input, { pendingStudentPhotoCount })
  }

  async getAppShellCounts(input: GetAppShellCountsInput): Promise<AppShellCounts> {
    this.checkActorSchool(input.schoolId)
    const base = this.baseService
    return base.atomicExecution.execute(async () => {
      const scopes = await base.access.overview.shellScopes(input)
      return base.repositories.dashboardProjections.appShell(input, scopes)
    }, { readSnapshot: true })
  }

  async getClassGroupTimetable(input: GetClassGroupTimetableInput): Promise<ClassGroupTimetable> {
    const repositories = await this.baseService.access.timetable.eventRepositories(input.classGroupId)
    return buildClassGroupTimetable(repositories, input)
  }

  getStudentSessionHistory(input: SessionHistoryInput & { studentId: string }) {
    return getStudentSessionHistory(this.baseService, input)
  }

  getTeacherSessionHistory(input: SessionHistoryInput & { teacherId: string, classGroupId?: string, classSubjectId?: string }) {
    return getTeacherSessionHistory(this.baseService, input)
  }

  async getTeacherTimetable(input: GetTeacherTimetableInput): Promise<TeacherTimetable> {
    const repositories = await this.baseService.access.timetable.teacherEventRepositories(input.teacherId)
    return buildTeacherTimetable(repositories, input)
  }

  async resolveTimetableSpace(input: ResolveTimetableSpaceInput): Promise<ResolvedTimetableCell[]> {
    const repositories = await this.baseService.access.timetable.spaceRepositories(input)
    return resolveTimetableSpace(repositories, input)
  }

  private checkActorSchool(schoolId: string): void {
    if (schoolId !== requireActorSchoolId(this.baseService.actor))
      throw new AuthorizationError(AuthorizationErrorCode.Forbidden)
  }
}

/** Exposes the service's workflows as getters so each command builds only the workflow it calls. */
function lazyWorkflowHandlers(service: SchoolService): Parameters<typeof createSchoolCommandHandlers>[0] {
  return {
    get conversations() { return service.conversationsWorkflow },
    get teacherCorrections() { return service.teacherCorrectionsWorkflow },
    get attendance() { return service.attendanceWorkflow },
    get legacyStaffAttendance() { return service.legacyStaffAttendanceWorkflow },
    get setup() { return service.setupWorkflow },
    get accessControl() { return service.accessControlWorkflow },
    get accountInvitation() { return service.accountInvitationWorkflow },
    get notificationTemplates() { return service.notificationTemplatesWorkflow },
    get academics() { return service.academicsWorkflow },
    get assessments() { return service.assessmentsWorkflow },
    get student() { return service.studentWorkflow },
    get scheduling() { return service.schedulingWorkflow },
    get timetableGeneration() { return service.timetableGenerationWorkflow },
    get communications() { return service.communicationsWorkflow },
    get behavior() { return service.behaviorWorkflow },
    get finance() { return service.financeWorkflow },
    get documents() { return service.documentsWorkflow },
    get familyFeedback() { return service.familyFeedbackWorkflow },
  }
}
