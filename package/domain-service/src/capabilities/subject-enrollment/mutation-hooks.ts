import type { SchoolScopedActorMetadata } from '@edaya/authorization'
import type { ClassSubject, StudentClassEnrollment, Subject } from '@edaya/core'
import type { SchoolRepositories } from '../../ports/school-repositories'
import type { EntityBusinessHooks } from '../../services/entities/managed-entity-service'
import type { AccessRepositories } from '../shared/repositories'
import type { SubjectParticipationRepositories } from './repositories'
import { createAccessPolicies } from '@edaya/authorization'
import { Permission } from '@edaya/core'
import { invalidateReportConfiguration, subjectReportConfigurationChanged } from '../academics/report-configuration'
import { reconcileOffering, reconcilePlacement, reconcileSubjectPolicy } from './reconcile'

export const placementParticipationHooks: EntityBusinessHooks<StudentClassEnrollment> = {
  postSave: (entity, previous, repositories: SubjectParticipationRepositories, actor) => reconcilePlacement(repositories, entity, previous, actor),
}

export const offeringParticipationHooks: EntityBusinessHooks<ClassSubject> = {
  postSave: (entity, previous, repositories: Pick<SchoolRepositories, 'academicPeriods' | 'academicYears' | 'assessmentDependencies' | 'assessmentResults' | 'assessments' | 'attendance' | 'attendanceSheets' | 'classGroups' | 'classSubjectProgress' | 'classSubjects' | 'enrollments' | 'incidents' | 'lessonSessions' | 'resourceAssignments' | 'results' | 'schools' | 'staffAssignments' | 'students' | 'subjectEnrollments' | 'subjects' | 'teacherCorrections'>, actor) => reconcileOffering(repositories, entity, previous, actor),
}

/** A saved subject: moving it within the report needs report configuration rights, then participation and report settings follow. */
export async function reconcileSubjectChange(repositories: AccessRepositories<'assessmentDependencies'>, entity: Subject, previous: Subject | undefined, actor: SchoolScopedActorMetadata): Promise<void> {
  if ((entity.reportModuleId ?? null) !== (previous?.reportModuleId ?? null) || (entity.reportOrder !== (previous?.reportOrder ?? 0))) {
    await createAccessPolicies({ actor, repositories }).assertResources(Permission.REPORT_CARD_CONFIGURE, 'gradeLevels', [entity.gradeLevelId])
  }
  await reconcileSubjectPolicy(repositories, entity, previous, actor)
  await subjectReportConfigurationChanged(entity, previous, repositories)
}

export const subjectParticipationHooks: EntityBusinessHooks<Subject> = {
  postSave: (entity, previous, repositories: AccessRepositories<'assessmentDependencies'>, actor) => reconcileSubjectChange(repositories, entity, previous, actor),
  postDelete: async (entity, repositories: Pick<SchoolRepositories, 'gradeLevels' | 'results'>) => { await invalidateReportConfiguration(repositories, entity.gradeLevelId, entity.academicYearId) },
}
