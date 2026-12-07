import type { SchoolRepositories } from '../../ports/school-repositories'

export const WORKFLOW_REPOSITORY_KEYS = {
  setup: ['administration', 'schools', 'academicYears', 'staffPermissionProfiles', 'gradeLevels', 'schoolNotificationTemplates', 'staffMembers', 'staffRoles', 'teachers'],
  accessControl: ['staffMembers', 'guardians', 'students', 'guardianLinks', 'teachers', 'staffPermissionProfiles', 'staffPermissionProfileBindings', 'staffPermissionAssignments', 'staffPermissionScopeDefaults', 'staffManualPermissionAssignments', 'academicYears', 'classGroups', 'gradeLevels', 'subjects'],
  academics: [
    'subjects',
    'subjectMatters',
    'reportModules',
    'assessments',
    'lessonSessions',
    'classGroups',
    'classSubjectProgress',
    'classSubjectMatters',
    'classSubjects',
    'gradeLevels',
    'teacherCorrections',
    'incidents',
    'studentDisciplinaryActions',
  ],
  assessments: [
    'gradeScales',
    'assessmentDependencies',
    'marksCorrections',
    'students',
    'lessonSessions',
    'academicPeriods',
    'results',
    'classSubjects',
    'reportModules',
    'subjects',
    'enrollments',
    'subjectEnrollments',
    'gradeLevels',
    'attendance',
    'attendanceSheets',
    'assessmentResults',
    'assessments',
    'classGroups',
    'documentIssuances',
    'documentNumberSeries',
    'attachments',
    'schools',
  ],
  student: [
    'students',
    'studentHealthProfiles',
    'enrollments',
    'subjectEnrollments',
    'guardianLinks',
    'gradeLevels',
    'guardians',
    'classGroups',
    'studentPhotoSubmissions',
    'attachments',
    'classSubjects',
    'subjects',
    'businessPreferences',
    'academicPeriods',
    'academicYears',
    'assessmentDependencies',
    'assessmentResults',
    'assessments',
    'attendance',
    'attendanceSheets',
    'lessonSessions',
    'results',
    'schools',
  ],
  scheduling: [
    'assessments',
    'teacherAssignments',
    'teacherUnavailabilities',
    'schedules',
    'calendarEvents',
    'attendance',
    'attendanceSheets',
    'lessonSessions',
    'students',
    'enrollments',
    'subjectEnrollments',
    'classGroups',
    'academicYears',
    'schools',
    'classSubjects',
    'subjects',
  ],
  communications: [
    'announcementTargets',
    'messageDeliveries',
    'announcements',
    'classGroups',
    'gradeLevels',
    'staffMembers',
    'guardians',
    'students',
    'guardianLinks',
    'enrollments',
    'subjectEnrollments',
    'teachers',
  ],
  behavior: [
    'studentIncidentInvolvements',
    'disciplinaryActions',
    'incidents',
    'students',
    'enrollments',
    'subjectEnrollments',
  ],
  finance: [
    'financeProjections',
    'schools',
    'catalogServices',
    'studentServiceEnrollments',
    'studentCharges',
    'studentYearAccounts',
    'students',
    'payments',
    'allocations',
    'studentAccountEntries',
    'academicYears',
    'guardianLinks',
  ],
  invitations: ['accountInvitations', 'staffMembers', 'guardians', 'students', 'guardianLinks', 'teachers', 'schools', 'schoolNotificationTemplates'],
  documents: [
    'documentIssuances',
    'documentNumberSeries',
    'schools',
    'academicYears',
    'academicPeriods',
    'students',
    'enrollments',
    'subjectEnrollments',
    'classGroups',
    'results',
    'attachments',
    'payments',
    'studentCharges',
    'studentYearAccounts',
    'allocations',
    'studentAccountEntries',
    'incidents',
    'lessonSessions',
    'schedules',
    'attendance',
    'attendanceSheets',
    'teachers',
    'teacherAssignments',
    'classSubjects',
    'subjects',
    'guardians',
    'guardianLinks',
  ],
  workflowBase: ['students', 'academicPeriods', 'classGroups'],
  gradingConfiguration: ['gradeLevels', 'academicYears', 'gradeScales'],
  reportConfiguration: ['gradeLevels', 'academicYears', 'subjects', 'reportModules', 'subjectCategories', 'results'],
  notificationTemplates: ['schoolNotificationTemplates', 'schools'],
  teacherCorrections: ['assessments', 'attendance', 'attendanceSheets', 'classGroups', 'classSubjectMatters', 'classSubjectProgress', 'documentIssuances', 'gradeLevels', 'incidents', 'lessonSessions', 'marksCorrections', 'results', 'staffMembers', 'studentDisciplinaryActions', 'studentIncidentInvolvements', 'students', 'subjectMatters', 'teacherCorrections', 'teachers'],
  attendance: ['attendance', 'attendanceSheets', 'lessonSessions', 'classGroups', 'students', 'enrollments', 'subjectEnrollments', 'teacherCorrections'],
  businessPreferences: ['businessPreferences', 'teachers', 'guardians'],
  conversations: ['conversations', 'staffMembers', 'schools', 'students', 'guardians', 'teachers'],
  timetableGeneration: [
    'academicYears',
    'classGroups',
    'gradeLevels',
    'schools',
    'classSubjects',
    'subjects',
    'teachers',
    'teacherAssignments',
    'teacherUnavailabilities',
    'lessonSessions',
    'calendarEvents',
    'periodDefinitions',
    'assessments',
    // Regeneration protection: references that keep a generated session in place.
    'attendance',
    'classSubjectProgress',
    'incidents',
    'staffAssignments',
    'resourceAssignments',
    'teacherCorrections',
  ],
  familyFeedback: [
    'familyFeedbackTemplates',
    'familyFeedbackCampaigns',
    'familyFeedbackCampaignClasses',
    'familyFeedbackTargets',
    'familyFeedbackSlots',
    'familyFeedbackResponses',
    'familyFeedbackSnapshots',
    'familyFeedbackCommentReadAudit',
    'teacherAssignments',
    'teachers',
    'classSubjects',
    'classGroups',
    'subjects',
    'academicYears',
    'academicPeriods',
    'enrollments',
    'subjectEnrollments',
    'students',
    'guardians',
    'guardianLinks',
    'staffMembers',
    'staffPermissionAssignments',
    'schools',
  ],
} as const satisfies Record<string, readonly (keyof SchoolRepositories)[]>

export type WorkflowRepositoryScope = keyof typeof WORKFLOW_REPOSITORY_KEYS

export type WorkflowRepositoryDeps<Workflow extends WorkflowRepositoryScope>
  = Pick<SchoolRepositories, (typeof WORKFLOW_REPOSITORY_KEYS)[Workflow][number]>

export function pickWorkflowRepositories<Workflow extends WorkflowRepositoryScope>(
  workflow: Workflow,
  repositories: SchoolRepositories,
): WorkflowRepositoryDeps<Workflow> {
  const keys = WORKFLOW_REPOSITORY_KEYS[workflow]
  const picked = {} as WorkflowRepositoryDeps<Workflow>
  for (const key of keys) {
    Object.assign(picked, { [key]: repositories[key] })
  }
  return picked
}

export type AccessControlWorkflowRepositories = WorkflowRepositoryDeps<'accessControl'>

export type InvitationWorkflowRepositories = WorkflowRepositoryDeps<'invitations'>

export type SetupWorkflowRepositories = WorkflowRepositoryDeps<'setup'>

export type AcademicsWorkflowRepositories = WorkflowRepositoryDeps<'academics'>

export type AssessmentsWorkflowRepositories = WorkflowRepositoryDeps<'assessments'>

export type StudentWorkflowRepositories = WorkflowRepositoryDeps<'student'>

export type SchedulingWorkflowRepositories = WorkflowRepositoryDeps<'scheduling'>

export type CommunicationsWorkflowRepositories = WorkflowRepositoryDeps<'communications'>

export type BehaviorWorkflowRepositories = WorkflowRepositoryDeps<'behavior'>

export type FinanceWorkflowRepositories = WorkflowRepositoryDeps<'finance'>

export type DocumentsWorkflowRepositories = WorkflowRepositoryDeps<'documents'>

export type WorkflowBaseRepositories = WorkflowRepositoryDeps<'workflowBase'>

export type GradingConfigurationWorkflowRepositories = WorkflowRepositoryDeps<'gradingConfiguration'>

export type ReportConfigurationWorkflowRepositories = WorkflowRepositoryDeps<'reportConfiguration'>

export type NotificationTemplatesWorkflowRepositories = WorkflowRepositoryDeps<'notificationTemplates'>

export type TeacherCorrectionsWorkflowRepositories = WorkflowRepositoryDeps<'teacherCorrections'>

export type AttendanceWorkflowRepositories = WorkflowRepositoryDeps<'attendance'>

export type BusinessPreferencesWorkflowRepositories = WorkflowRepositoryDeps<'businessPreferences'>

export type ConversationsWorkflowRepositories = WorkflowRepositoryDeps<'conversations'>

export type TimetableGenerationWorkflowRepositories = WorkflowRepositoryDeps<'timetableGeneration'>

export type FamilyFeedbackWorkflowRepositories = WorkflowRepositoryDeps<'familyFeedback'>
