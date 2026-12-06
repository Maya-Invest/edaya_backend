import type { AcademicDiscipline, PlacementStatus, StaffRole, StudentAcademicYearProfile, TeacherAcademicYearProfile } from '@edaya/core'
import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { EntityConfigFactory } from '../../../services/entities/entity-config'
import { BusinessRuleViolationError } from '@edaya/core'
import { config } from '../../../services/entities/entity-config'
import { directSchoolTenant } from '../../../services/entities/entity-config/tenant'
import { placementProfileBillingHooks } from '../../finance/auto-billing-hooks'
import { repositoriesOf } from '../../shared/repositories'
import { denyResourceAccess } from '../access'

async function validateCatalogScope(record: AcademicDiscipline | PlacementStatus | StaffRole, existing: AcademicDiscipline | PlacementStatus | StaffRole | undefined) {
  if (existing && record.schoolId !== existing.schoolId)
    throw new BusinessRuleViolationError('CATALOGUE_SCHOOL_IMMUTABLE', 'A catalogue entry cannot move to another school')
}

export const academicDisciplineConfig: EntityConfigFactory<AcademicDiscipline> = ({ repositories, atomicExecution }) => config({
  repository: repositories.academicDisciplines,
  tenant: directSchoolTenant(),
  resource: 'academicDisciplines',
  atomicExecution,
  writeLockGroup: 'academic-state',
  gates: {
    preSave: async (record, existing) => { await validateCatalogScope(record, existing) },
    preDelete: async (record, repos: Pick<SchoolRepositories, 'subjects' | 'teacherAcademicYearProfiles'>) => {
      if (await repos.subjects.count({ disciplineId: record.id }) || (await repos.teacherAcademicYearProfiles.list({ schoolId: record.schoolId })).some(profile => profile.disciplineIds.includes(record.id)))
        throw new BusinessRuleViolationError('DISCIPLINE_IN_USE', 'Deactivate a discipline that is referenced by subjects or teachers')
    },
  },
})
export const placementStatusConfig: EntityConfigFactory<PlacementStatus> = ({ repositories, atomicExecution }) => config({
  repository: repositories.placementStatuses,
  tenant: directSchoolTenant(),
  resource: 'placementStatuses',
  atomicExecution,
  writeLockGroup: 'academic-state',
  gates: {
    preSave: async (record, existing) => { await validateCatalogScope(record, existing) },
    preDelete: async (record, repos: Pick<SchoolRepositories, 'catalogServices' | 'studentAcademicYearProfiles'>) => {
      if (await repos.studentAcademicYearProfiles.count({ placementStatusId: record.id }) || (await repos.catalogServices.list({ schoolId: record.schoolId })).some(fee => fee.autoBilling.mode === 'matching' && fee.autoBilling.placementStatusIds?.includes(record.id)))
        throw new BusinessRuleViolationError('PLACEMENT_STATUS_IN_USE', 'Deactivate a placement status that is referenced by students')
    },
  },
})
export const staffRoleConfig: EntityConfigFactory<StaffRole> = ({ repositories, atomicExecution }) => config({
  repository: repositories.staffRoles,
  tenant: directSchoolTenant(),
  resource: 'staffRoles',
  atomicExecution,
  writeLockGroup: 'academic-state',
  gates: {
    preSave: async (record, existing) => { await validateCatalogScope(record, existing) },
    preDelete: async (record, repos: Pick<SchoolRepositories, 'staffMembers'>) => {
      const members = await repos.staffMembers.list({ schoolId: record.schoolId })
      const inUse = members.some(member => member.profileRole === record.shortName || member.profileRole === record.id || member.profileRole === record.name)
      if (inUse)
        throw new BusinessRuleViolationError('STAFF_ROLE_IN_USE', 'Deactivate a staff role that is assigned to staff members')
    },
  },
})

async function validateYear(record: StudentAcademicYearProfile | TeacherAcademicYearProfile, existing: StudentAcademicYearProfile | TeacherAcademicYearProfile | undefined, repos: Pick<SchoolRepositories, 'academicYears'>) {
  const year = await repos.academicYears.findById(record.academicYearId)
  if (!year || year.schoolId !== record.schoolId)
    denyResourceAccess()
  if (existing && (record.schoolId !== existing.schoolId || record.academicYearId !== existing.academicYearId || ('studentId' in record && 'studentId' in existing ? record.studentId !== existing.studentId : 'teacherId' in record && 'teacherId' in existing && record.teacherId !== existing.teacherId)))
    throw new BusinessRuleViolationError('ANNUAL_PROFILE_IDENTITY_IMMUTABLE', 'An annual profile cannot move between people, schools or years')
}
export const studentAcademicYearProfileConfig: EntityConfigFactory<StudentAcademicYearProfile> = (context) => {
  const repositories = repositoriesOf(context, ['studentAcademicYearProfiles'])
  return config({
    repository: repositories.studentAcademicYearProfiles,
    tenant: directSchoolTenant(),
    resource: 'studentAcademicYearProfiles',
    atomicExecution: context.atomicExecution,
    writeLockGroup: 'academic-state',
    hooks: placementProfileBillingHooks(context),
    gates: { preSave: async (record, existing, repos: Pick<SchoolRepositories, 'academicYears' | 'placementStatuses' | 'studentAcademicYearProfiles' | 'students'>) => {
      await validateYear(record, existing, repos)
      const student = await repos.students.findById(record.studentId)
      if (!student || student.schoolId !== record.schoolId)
        denyResourceAccess()
      const duplicate = await repos.studentAcademicYearProfiles.findOne({ schoolId: record.schoolId, studentId: record.studentId, academicYearId: record.academicYearId })
      if (duplicate && duplicate.id !== record.id)
        throw new BusinessRuleViolationError('ANNUAL_PROFILE_EXISTS', 'An annual profile already exists')
      if (record.placementStatusId) {
        const status = await repos.placementStatuses.findById(record.placementStatusId)
        if (!status || status.schoolId !== record.schoolId)
          denyResourceAccess()
        if (!status.isActive && existing?.placementStatusId !== status.id)
          throw new BusinessRuleViolationError('PLACEMENT_STATUS_INACTIVE', 'Select an active placement status')
      }
    } },
  })
}
export const teacherAcademicYearProfileConfig: EntityConfigFactory<TeacherAcademicYearProfile> = ({ repositories, atomicExecution }) => config({
  repository: repositories.teacherAcademicYearProfiles,
  tenant: directSchoolTenant(),
  resource: 'teacherAcademicYearProfiles',
  atomicExecution,
  writeLockGroup: 'academic-state',
  gates: { preSave: async (record, existing, repos: Pick<SchoolRepositories, 'academicDisciplines' | 'academicYears' | 'teacherAcademicYearProfiles' | 'teachers'>) => {
    await validateYear(record, existing, repos)
    const teacher = await repos.teachers.findById(record.teacherId)
    if (!teacher || teacher.schoolId !== record.schoolId)
      denyResourceAccess()
    const duplicate = await repos.teacherAcademicYearProfiles.findOne({ schoolId: record.schoolId, teacherId: record.teacherId, academicYearId: record.academicYearId })
    if (duplicate && duplicate.id !== record.id)
      throw new BusinessRuleViolationError('ANNUAL_PROFILE_EXISTS', 'An annual profile already exists')
    for (const id of record.disciplineIds) {
      const discipline = await repos.academicDisciplines.findById(id)
      if (!discipline || discipline.schoolId !== record.schoolId)
        denyResourceAccess()
      if (!discipline.isActive && !existing?.disciplineIds.includes(id))
        throw new BusinessRuleViolationError('DISCIPLINE_INACTIVE', 'Select active disciplines')
    }
  } },
})
