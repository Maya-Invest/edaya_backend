import type { SchoolRepositories } from '../../ports/school-repositories'
import type { CommandExecution } from '../../services/commands/command-execution'
import type { SchoolService } from '../../services/school-service'
import type { ActorMetadata } from './access'

/** Public onboarding surface of `SchoolApplication` / `ApiSchoolApplication`. */
export interface OnboardingSchoolApplication {
  readonly repositories: Pick<SchoolRepositories, 'administration' | 'academicDisciplines' | 'academicPeriods' | 'academicYears' | 'advanceOnboardingProgress' | 'classGroups' | 'classSubjectMatters' | 'classSubjects' | 'familyFeedbackTemplates' | 'gradeLevels' | 'gradeScales' | 'guardians' | 'reportModules' | 's2sClients' | 'schools' | 'staffMembers' | 'staffPermissionAssignments' | 'staffPermissionProfiles' | 'students' | 'subjectCategories' | 'subjectMatters' | 'subjects' | 'teachers'>
  readonly commandExecution: CommandExecution
  forActor: (actor: ActorMetadata) => SchoolService
}
