import type { AcademicPeriod, AcademicPeriodInput, AcademicYear, AssignTeacherInput, Attachment, AttachmentInput, ClassGroupInput, GradeLevel, GradeLevelInput, HumanIdentifierGroup, PeriodDefinition, PeriodDefinitionInput, RemoveClassGroupInput, RemoveStaffAssignmentInput, RemoveStaffMemberInput, RemoveTeacherAssignmentInput, RemoveTeacherInput, Resource, ResourceAssignmentInput, ResourceInput, School, SchoolInput, StaffAssignment, StaffAssignmentInput, StaffMember, StaffMemberInput, StaffProfileRole, Teacher, TeacherAssignment, TeacherInput, UpdateTeacherProfileInput, UpdateTeacherStatusInput } from '@edaya/core'
import type { BaseSchoolService } from '../../services/base-school-service'
import type { SetupWorkflowRepositories } from '../../services/runtime/workflow-repository-catalog'
import { AcademicPeriod as AcademicPeriodEntity, AcademicYear as AcademicYearEntity, AccountInvitationKind, assignTeacherSchema, AttachmentOwnerKind, BusinessRuleViolationError, ClassGroup, GradeLevel as GradeLevelEntity, PeriodDefinition as PeriodDefinitionEntity, removeClassGroupSchema, removeStaffAssignmentSchema, removeStaffMemberSchema, removeTeacherAssignmentSchema, removeTeacherSchema, ResourceAssignment, Resource as ResourceEntity, School as SchoolEntity, StaffAssignment as StaffAssignmentEntity, StaffMember as StaffMemberEntity, TeacherAssignment as TeacherAssignmentEntity, Teacher as TeacherEntity, updateTeacherProfileSchema, updateTeacherStatusSchema, withShortName } from '@edaya/core'
import { schoolCommandScope } from '../../services/commands/school-command-scope'
import { requireSchool } from '../../services/require-school'
import { pickWorkflowRepositories } from '../../services/runtime/workflow-repository-catalog'
import { academicStateLock } from '../academics/marks-state'
import { syncSubjectsToClassGroup } from '../academics/subject-sync'
import { ensureSchoolPermissionProfiles } from '../access-control/seed-staff-permission-profiles'
import { externalChannels } from '../administration/contracts'
import { initialSchoolPolicy } from '../administration/policy'
import { completeAttachmentUpload } from '../files/attachment-uploads'
import { assertImmediatePortraitPhotoUrl } from '../files/profile-photo-access'
import { assertGenericAttachmentIsNotPortrait } from '../files/profile-photo-uploads'
import { removeAttachment } from '../files/remove-attachment'

import { scheduleAccountInvitationIfEligible } from '../invitations'
import { seedSchoolNotificationTemplates } from '../notifications/templates/seed-school-notification-templates'
import { BaseServiceWorkflow } from '../shared/base-service-workflow'
import { applyEdits } from '../shared/edits'
import { defaultStaffRoleEntities } from '../students/intake'
import { denyResourceAccess } from './access'

export interface CreateAcademicYearInput {
  id: string
  schoolId: string
  name: string
  shortName?: string
  startDate: Date
  endDate: Date
  createdAt?: Date
}

export interface PublishAcademicYearInput {
  academicYearId: string
}

export interface ArchiveAcademicYearInput {
  academicYearId: string
}

export type RegisterSchoolInput = SchoolInput

export interface UpdateSchoolConfigurationInput extends Partial<Omit<SchoolInput, 'id' | 'createdAt'>> {
  schoolId: string
}

export type CreateAcademicPeriodInput = AcademicPeriodInput

export interface PublishAcademicPeriodInput {
  academicPeriodId: string
}

export type CreateClassGroupInput = ClassGroupInput

export interface UpdateClassGroupConfigurationInput extends Partial<ClassGroupInput> {
  classGroupId: string
}

export type RegisterStaffMemberInput = Omit<StaffMemberInput, 'id'> & {
  requestId?: string
  id?: string
  sendAccountInvitation?: boolean
}

export type RegisterTeacherInput = Omit<TeacherInput, 'id'> & {
  requestId?: string
  id?: string
}

export interface UpdateTeacherSelfProfileInput {
  firstName: string
  lastName: string
  email?: string | null
  phone?: string | null
}

export interface UpdateStaffMemberStatusInput {
  staffId: string
  isActive: boolean
}

export interface UpdateStaffMemberProfileInput {
  phone?: string | null
  staffId: string
  firstName?: string
  lastName?: string
  identifier?: string | null
  email?: string | null
  photoUrl?: string | null
  profileRole?: StaffProfileRole | null
}

export type AssignStaffInput = StaffAssignmentInput
export type AssignResourceInput = ResourceAssignmentInput

export interface RemoveResourceAssignmentInput {
  resourceAssignmentId?: string
  id?: string
}

export type RegisterAttachmentInput = AttachmentInput

export type ConfigureGradeLevelInput = GradeLevelInput
export type ConfigurePeriodDefinitionInput = PeriodDefinitionInput & { schoolId?: string }
export type ConfigureResourceInput = ResourceInput & { schoolId?: string }

function patchOptionalText(existing: string | undefined, incoming: string | null | undefined): string | undefined {
  if (incoming === undefined)
    return existing
  const value = incoming?.trim()
  return value || undefined
}

export interface RemoveAttachmentInput {
  attachmentId?: string
  id?: string
}

export class SetupServiceWorkflow extends BaseServiceWorkflow {
  private readonly repositories: SetupWorkflowRepositories

  constructor(base: BaseSchoolService) {
    super(base)
    this.repositories = pickWorkflowRepositories('setup', base.repositories)
  }

  async correctHumanIdentifier(input: { group: HumanIdentifierGroup, entityId: string, expectedIdentifier: string | null, identifier: string | null, requestId: string }): Promise<{
    id: string
    identifier: string | null
  }> {
    const base = this.baseService
    const key = { students: 'students', teachers: 'teachers', guardians: 'guardians', staff: 'staffMembers' }[input.group] as 'students' | 'teachers' | 'guardians' | 'staffMembers'
    const scope = await schoolCommandScope(base.actor, 'correctHumanIdentifier', input.requestId)
    return base.commandExecution.execute({ scope, input, resultMode: 'ordinary', authorize: async () => {
      await base.access.identities.assertCorrectIdentifier()
    }, execute: () => base.atomicExecution.execute(async () => {
      const current = await base.entities[key].findById(input.entityId)
      if (!current || (current.identifier ?? null) !== input.expectedIdentifier)
        throw new BusinessRuleViolationError('IDENTIFIER_REVIEW_STALE', 'The current identifier changed')
      if ('accountKind' in current && current.accountKind === 'service')
        throw new BusinessRuleViolationError('SERVICE_ACCOUNT_IDENTIFIER_FORBIDDEN', 'Service accounts use name and short name')
      const updated = current.copyWith({ identifier: input.identifier })
      await base.entities[key].save(updated as never, true)
      return { id: current.id, identifier: updated.identifier ?? null }
    }, { lockKeys: [`human-profile:${key}:${input.entityId}`] }), persistResult: result => result, replay: async result => result, audit: result => [{ event: 'human-identifier-corrected', resourceType: key, resourceId: result.id, details: { previousIdentifier: input.expectedIdentifier, identifier: result.identifier } }] })
  }

  async registerSchool(input: RegisterSchoolInput): Promise<School> {
    return this.baseService.atomicExecution.execute(async () => {
      await this.baseService.access.school.assertRegister()
      const school = new SchoolEntity(withShortName(input))
      const store = this.repositories.administration
      if (store && !await this.repositories.schools.findById(school.id) && !await store.get('school', school.id)) {
        await this.baseService.entities.schools.save(school)
        await store.put('school', school.id, { ...initialSchoolPolicy, notifications: { enabled: [...externalChannels], preferred: 'email' } }, 0, school.id)
      }
      else {
        await this.baseService.entities.schools.save(school)
      }
      await seedSchoolNotificationTemplates(this.repositories, school.id)
      await ensureSchoolPermissionProfiles(this.repositories, school.id)
      const existingRoles = await this.repositories.staffRoles.list({ schoolId: school.id })
      if (existingRoles.length === 0) {
        for (const role of defaultStaffRoleEntities(school.id)) {
          await this.repositories.staffRoles.save(role)
        }
      }
      return school
    })
  }

  async updateSchoolConfiguration({ schoolId, ...changes }: UpdateSchoolConfigurationInput): Promise<School> {
    return this.baseService.atomicExecution.execute(async () => {
      const existing = await this.requireEntity(this.baseService.entities.schools, schoolId)
      await this.baseService.access.school.assertManageLifecycle()
      const ownerSubjectId = changes.ownerSubjectId === undefined ? existing.ownerSubjectId : changes.ownerSubjectId
      const school = new SchoolEntity(withShortName({
        id: existing.id,
        name: changes.name ?? existing.name,
        timeZone: changes.timeZone ?? existing.timeZone,
        financeCurrency: changes.financeCurrency ?? existing.financeCurrency,
        ownerSubjectId,
        pendingOwnerStaffId: changes.pendingOwnerStaffId === undefined
          ? existing.pendingOwnerStaffId
          : changes.pendingOwnerStaffId,
        shortName: changes.shortName ?? existing.shortName,
        country: changes.country === undefined ? existing.country : changes.country,
        city: changes.city === undefined ? existing.city : changes.city,
        enforceScheduleConflicts: changes.enforceScheduleConflicts ?? existing.enforceScheduleConflicts,
        timetableEnforceWorkloadFulfillment: changes.timetableEnforceWorkloadFulfillment ?? existing.timetableEnforceWorkloadFulfillment,
        timetableExcludeBreakSlots: changes.timetableExcludeBreakSlots ?? existing.timetableExcludeBreakSlots,
        timetableMinDayGapSameSubject: changes.timetableMinDayGapSameSubject ?? existing.timetableMinDayGapSameSubject,
        timetablePreferredPeriodDefinitionIds: changes.timetablePreferredPeriodDefinitionIds ?? existing.timetablePreferredPeriodDefinitionIds,
        timetableAllowUnassignedTeacherPlacements: changes.timetableAllowUnassignedTeacherPlacements ?? existing.timetableAllowUnassignedTeacherPlacements,
        timetableUseHomeroomTeacherFallback: changes.timetableUseHomeroomTeacherFallback ?? existing.timetableUseHomeroomTeacherFallback,
        timetableGenerationMode: changes.timetableGenerationMode ?? existing.timetableGenerationMode,
        timetableMinPeriodSpan: changes.timetableMinPeriodSpan ?? existing.timetableMinPeriodSpan,
        timetableMaxPeriodSpan: changes.timetableMaxPeriodSpan ?? existing.timetableMaxPeriodSpan,
        postalAddress: patchOptionalText(existing.postalAddress, changes.postalAddress),
        phone: patchOptionalText(existing.phone, changes.phone),
        email: patchOptionalText(existing.email, changes.email),
        schoolCode: patchOptionalText(existing.schoolCode, changes.schoolCode),
        issuingName: patchOptionalText(existing.issuingName, changes.issuingName),
        logoAttachmentId: existing.logoAttachmentId,
        crestAttachmentId: existing.crestAttachmentId,
        stampAttachmentId: existing.stampAttachmentId,
        signatureAttachmentId: existing.signatureAttachmentId,
        issuanceAssetVersion: existing.issuanceAssetVersion,
        publicBrandingPurposes: changes.publicBrandingPurposes === undefined
          ? existing.publicBrandingPurposes
          : changes.publicBrandingPurposes,
        createdAt: existing.createdAt,
      }))
      await this.baseService.entities.schools.save(school)
      return school
    })
  }

  async createAcademicYear({
    id,
    schoolId,
    name,
    shortName,
    startDate,
    endDate,
    createdAt,
  }: CreateAcademicYearInput): Promise<AcademicYear> {
    return this.baseService.atomicExecution.execute(async () => {
      this.checkActorSchool(schoolId)
      await this.baseService.access.school.assertConfigureStructure()
      await requireSchool(this.repositories.schools, schoolId)

      return this.baseService.atomicExecution.execute(async () => {
        const academicYear = new AcademicYearEntity(withShortName({
          id,
          schoolId,
          name,
          shortName,
          startDate,
          endDate,
          status: 'draft',
          createdAt,
        }))
        await this.baseService.entities.academicYears.save(academicYear)
        return academicYear
      })
    })
  }

  async publishAcademicYear({ academicYearId }: PublishAcademicYearInput): Promise<AcademicYear> {
    return this.baseService.atomicExecution.execute(async () => {
      const academicYear = await this.repositories.academicYears.findById(academicYearId)
      if (!academicYear) {
        denyResourceAccess()
      }
      this.checkActorSchool(academicYear.schoolId)
      await this.baseService.access.school.assertManageLifecycle()

      if (academicYear.status !== 'draft') {
        throw new BusinessRuleViolationError(
          'ACADEMIC_YEAR_NOT_DRAFT',
          `Academic year ${academicYearId} must be draft to publish`,
        )
      }

      return this.baseService.atomicExecution.execute(async () => {
        const publishedYears = await this.repositories.academicYears.list({
          schoolId: academicYear.schoolId,
          status: 'published',
        })
        if (publishedYears.length > 0) {
          throw new BusinessRuleViolationError(
            'ACADEMIC_YEAR_ALREADY_PUBLISHED',
            'Another academic year is already published. Archive it before publishing a new one.',
          )
        }

        const published = new AcademicYearEntity(withShortName({
          id: academicYear.id,
          schoolId: academicYear.schoolId,
          name: academicYear.name,
          shortName: academicYear.shortName,
          startDate: academicYear.startDate,
          endDate: academicYear.endDate,
          status: 'published',
          createdAt: academicYear.createdAt,
        }))
        await this.baseService.entities.academicYears.save(published)
        return published
      })
    })
  }

  async archiveAcademicYear({ academicYearId }: ArchiveAcademicYearInput): Promise<AcademicYear> {
    return this.baseService.atomicExecution.execute(async () => {
      const academicYear = await this.repositories.academicYears.findById(academicYearId)
      if (!academicYear) {
        denyResourceAccess()
      }
      this.checkActorSchool(academicYear.schoolId)
      await this.baseService.access.school.assertManageLifecycle()

      if (academicYear.status !== 'published') {
        throw new BusinessRuleViolationError(
          'ACADEMIC_YEAR_NOT_PUBLISHED',
          `Academic year ${academicYearId} must be published to archive`,
        )
      }

      return this.baseService.atomicExecution.execute(async () => {
        const archived = new AcademicYearEntity(withShortName({
          id: academicYear.id,
          schoolId: academicYear.schoolId,
          name: academicYear.name,
          shortName: academicYear.shortName,
          startDate: academicYear.startDate,
          endDate: academicYear.endDate,
          status: 'archived',
          createdAt: academicYear.createdAt,
        }))
        await this.baseService.entities.academicYears.save(archived)
        return archived
      })
    })
  }

  async createAcademicPeriod(input: CreateAcademicPeriodInput): Promise<AcademicPeriod> {
    return this.baseService.atomicExecution.execute(async () => {
      const period = new AcademicPeriodEntity(withShortName(input))
      await this.baseService.entities.academicPeriods.save(period)
      return period
    })
  }

  async publishAcademicPeriod({ academicPeriodId }: PublishAcademicPeriodInput): Promise<AcademicPeriod> {
    return this.baseService.atomicExecution.execute(async () => {
      const existing = await this.requireEntity(this.baseService.entities.academicPeriods, academicPeriodId)
      await this.baseService.access.school.assertManageLifecycle()
      const period = new AcademicPeriodEntity(withShortName({
        id: existing.id,
        schoolId: existing.schoolId,
        academicYearId: existing.academicYearId,
        name: existing.name,
        shortName: existing.shortName,
        type: existing.type,
        startDate: existing.startDate,
        endDate: existing.endDate,
        isPublished: true,
        createdAt: existing.createdAt,
      }))
      await this.baseService.entities.academicPeriods.save(period)
      return period
    })
  }

  async createClassGroup(input: CreateClassGroupInput, mirroredOfferingIds: Record<string, string> = {}): Promise<ClassGroup> {
    return this.baseService.atomicExecution.execute(async () => {
      const classGroup = await this.saveConstructed(this.baseService.entities.classGroups, new ClassGroup(await this.namedInput('classGroups', input)))
      await this.baseService.atomicExecution.execute(async () => {
        await syncSubjectsToClassGroup(this.baseService, classGroup, Object.fromEntries(Object.entries(mirroredOfferingIds).map(([subjectId, classSubjectId]) => [subjectId, { classSubjectId }])))
      })
      return classGroup
    })
  }

  async updateClassGroupConfiguration({ classGroupId, ...changes }: UpdateClassGroupConfigurationInput): Promise<ClassGroup> {
    return this.baseService.atomicExecution.execute(async () => {
      const existing = await this.requireEntity(this.baseService.entities.classGroups, classGroupId)
      const classGroup = existing.copyWith(changes)
      await this.baseService.entities.classGroups.save(classGroup)
      return classGroup
    })
  }

  async registerStaffMember(staffMemberInput: RegisterStaffMemberInput): Promise<StaffMember> {
    return this.createHuman('staff', staffMemberInput, async (staffMemberInput) => {
      const { sendAccountInvitation, ...entityInput } = staffMemberInput
      const id = await this.allocateNewEntityId(
        candidate => this.repositories.staffMembers.findById(candidate),
        entityInput.id,
        'STAFF_MEMBER_ID_ALREADY_EXISTS',
        'Staff member',
      )
      const staffMember = await this.saveConstructed(
        this.baseService.entities.staffMembers,
        new StaffMemberEntity({ ...entityInput, id }),
      )

      await scheduleAccountInvitationIfEligible(
        this.baseService,
        {
          kind: AccountInvitationKind.Staff,
          targetId: staffMember.id,
          sendAccountInvitation,
          inviteEmail: staffMember.email,
        },
        staffMember,
      )
      return staffMember
    })
  }

  async registerTeacher(teacherInput: RegisterTeacherInput): Promise<Teacher> {
    return this.createHuman('teachers', teacherInput, async (teacherInput) => {
      const id = await this.allocateNewEntityId(
        candidate => this.repositories.teachers.findById(candidate),
        teacherInput.id,
        'TEACHER_ID_ALREADY_EXISTS',
        'Teacher',
      )
      return this.saveConstructed(
        this.baseService.entities.teachers,
        new TeacherEntity({ ...teacherInput, id }),
      )
    })
  }

  async updateTeacherSelfProfile(input: UpdateTeacherSelfProfileInput): Promise<Teacher> {
    return this.baseService.atomicExecution.execute(async () => {
      const actor = this.baseService.actor
      if (actor.kind !== 'teacher')
        denyResourceAccess()
      const existing = await this.requireEntity(this.baseService.entities.teachers, actor.teacherId)
      const email = input.email === undefined ? existing.email : input.email?.trim() || undefined
      const phone = input.phone === undefined ? existing.phone : input.phone?.trim() || undefined
      return this.saveConstructed(this.baseService.entities.teachers, new TeacherEntity({
        ...existing.data,
        firstName: input.firstName.trim(),
        lastName: input.lastName.trim(),
        email,
        phone,
      }))
    })
  }

  async updateStaffMemberStatus({ staffId, isActive }: UpdateStaffMemberStatusInput): Promise<StaffMember> {
    return this.baseService.atomicExecution.execute(async () => {
      const existing = await this.requireEntity(this.baseService.entities.staffMembers, staffId)
      const staffMember = await this.saveConstructed(this.baseService.entities.staffMembers, new StaffMemberEntity({
        id: existing.id,
        schoolId: existing.schoolId,
        firstName: existing.firstName,
        lastName: existing.lastName,
        identifier: existing.identifier,
        name: existing.data.name,
        shortName: existing.data.shortName,
        email: existing.email,
        phone: existing.phone,
        photoUrl: existing.photoUrl,
        notificationEmail: existing.notificationEmail,
        notificationPhone: existing.notificationPhone,
        subjectId: existing.subjectId,
        accountKind: existing.accountKind,
        serviceId: existing.serviceId,
        createdBySubjectId: existing.createdBySubjectId,
        serviceElevated: existing.serviceElevated,
        isActive,
        profileRole: existing.profileRole,
        onboardingWizardCompletedAt: existing.onboardingWizardCompletedAt,
        onboardingMaxReachedStep: existing.onboardingMaxReachedStep,
        createdAt: existing.createdAt,
      }))
      return staffMember
    })
  }

  async updateStaffMemberProfile({ staffId, ...changes }: UpdateStaffMemberProfileInput): Promise<StaffMember> {
    return this.baseService.atomicExecution.execute(async () => {
      const existing = await this.requireEntity(this.baseService.entities.staffMembers, staffId)
      await assertImmediatePortraitPhotoUrl(this.baseService, AttachmentOwnerKind.Staff, staffId, changes.photoUrl)
      const staffMember = await this.saveConstructed(this.baseService.entities.staffMembers, new StaffMemberEntity({
        id: existing.id,
        schoolId: existing.schoolId,
        firstName: changes.firstName ?? existing.firstName,
        lastName: changes.lastName ?? existing.lastName,
        name: existing.data.name,
        shortName: existing.data.shortName,
        identifier: changes.identifier === undefined ? existing.identifier : (changes.identifier ?? undefined),
        email: changes.email === undefined ? existing.email : (changes.email ?? undefined),
        phone: changes.phone === undefined ? existing.phone : (changes.phone ?? undefined),
        photoUrl: changes.photoUrl === undefined ? existing.photoUrl : (changes.photoUrl ?? undefined),
        notificationEmail: existing.notificationEmail,
        notificationPhone: existing.notificationPhone,
        subjectId: existing.subjectId,
        accountKind: existing.accountKind,
        serviceId: existing.serviceId,
        createdBySubjectId: existing.createdBySubjectId,
        serviceElevated: existing.serviceElevated,
        isActive: existing.isActive,
        profileRole: changes.profileRole === undefined ? existing.profileRole : (changes.profileRole ?? undefined),
        onboardingWizardCompletedAt: existing.onboardingWizardCompletedAt,
        onboardingMaxReachedStep: existing.onboardingMaxReachedStep,
        createdAt: existing.createdAt,
      }))
      return staffMember
    })
  }

  async configureGradeLevel(input: GradeLevelInput): Promise<GradeLevel> {
    return this.baseService.atomicExecution.execute(async () => {
      this.checkActorSchool(input.schoolId)
      const scope = await this.baseService.access.entity('gradeLevels').readScope()
      const existing = await this.repositories.gradeLevels.forAccess(scope).findById(input.id)
      return this.saveConstructed(this.baseService.entities.gradeLevels, new GradeLevelEntity(await this.namedInput('gradeLevels', { ...input, gradingPolicies: existing?.gradingPolicies ?? [] })))
    }, { lockKeys: [academicStateLock(this.baseService.actor.schoolId)] })
  }

  async configurePeriodDefinition(input: PeriodDefinitionInput & { schoolId?: string }): Promise<PeriodDefinition> {
    return this.baseService.atomicExecution.execute(async () => {
      const schoolId = input.schoolId ?? this.baseService.actor.schoolId
      this.checkActorSchool(schoolId)
      return this.saveConstructed(
        this.baseService.entities.periodDefinitions,
        new PeriodDefinitionEntity(await this.namedInput('periodDefinitions', { ...input, schoolId })),
      )
    })
  }

  async configureResource(input: ResourceInput & { schoolId?: string }): Promise<Resource> {
    return this.baseService.atomicExecution.execute(async () => {
      const schoolId = input.schoolId ?? this.baseService.actor.schoolId
      this.checkActorSchool(schoolId)
      return this.saveConstructed(
        this.baseService.entities.resources,
        new ResourceEntity(await this.namedInput('resources', { ...input, schoolId })),
      )
    })
  }

  async assignStaffToClass(input: AssignStaffInput): Promise<StaffAssignment> {
    return this.baseService.atomicExecution.execute(async () => {
      return this.saveStaffAssignment(input)
    })
  }

  async assignStaffToClassSubject(input: AssignStaffInput): Promise<StaffAssignment> {
    return this.baseService.atomicExecution.execute(async () => {
      return this.saveStaffAssignment(input)
    })
  }

  async assignStaffToLessonSession(input: AssignStaffInput): Promise<StaffAssignment> {
    return this.baseService.atomicExecution.execute(async () => {
      return this.saveStaffAssignment(input)
    })
  }

  async assignResourceToClass(input: AssignResourceInput): Promise<ResourceAssignment> {
    return this.baseService.atomicExecution.execute(async () => {
      return this.saveConstructed(this.baseService.entities.resourceAssignments, new ResourceAssignment(input))
    })
  }

  async assignResourceToLessonSession(input: AssignResourceInput): Promise<ResourceAssignment> {
    return this.baseService.atomicExecution.execute(async () => {
      return this.saveConstructed(this.baseService.entities.resourceAssignments, new ResourceAssignment(input))
    })
  }

  async removeResourceAssignment({ resourceAssignmentId, id }: RemoveResourceAssignmentInput): Promise<void> {
    return this.baseService.atomicExecution.execute(async () => {
      await this.baseService.entities.resourceAssignments.delete(resourceAssignmentId ?? id ?? '')
    })
  }

  /** Any scope (school, class, class subject or lesson); the scoped assign commands are kept for existing clients. */
  async assignStaff(input: AssignStaffInput): Promise<StaffAssignment> {
    return this.baseService.atomicExecution.execute(async () => this.saveStaffAssignment(input))
  }

  async removeStaffAssignment(raw: RemoveStaffAssignmentInput): Promise<void> {
    const { staffAssignmentId } = removeStaffAssignmentSchema.parse(raw)
    return this.baseService.atomicExecution.execute(async () => {
      await this.requireEntity(this.baseService.entities.staffAssignments, staffAssignmentId)
      await this.baseService.entities.staffAssignments.delete(staffAssignmentId)
    })
  }

  async removeStaffMember(raw: RemoveStaffMemberInput): Promise<void> {
    const { staffId } = removeStaffMemberSchema.parse(raw)
    return this.baseService.atomicExecution.execute(async () => {
      await this.requireEntity(this.baseService.entities.staffMembers, staffId)
      await this.baseService.entities.staffMembers.delete(staffId)
    })
  }

  /** Staff edit of a teacher's identity and contact details; omitted fields keep their value and null clears one. */
  async updateTeacherProfile(raw: UpdateTeacherProfileInput): Promise<Teacher> {
    const { teacherId, ...changes } = updateTeacherProfileSchema.parse(raw)
    return this.baseService.atomicExecution.execute(async () => {
      const existing = await this.requireEntity(this.baseService.entities.teachers, teacherId)
      await assertImmediatePortraitPhotoUrl(this.baseService, AttachmentOwnerKind.Teacher, teacherId, changes.photoUrl)
      return this.saveConstructed(this.baseService.entities.teachers, new TeacherEntity(applyEdits(existing.data, changes)))
    })
  }

  async updateTeacherStatus(raw: UpdateTeacherStatusInput): Promise<Teacher> {
    const { teacherId, isActive } = updateTeacherStatusSchema.parse(raw)
    return this.baseService.atomicExecution.execute(async () => {
      const existing = await this.requireEntity(this.baseService.entities.teachers, teacherId)
      return this.saveConstructed(this.baseService.entities.teachers, new TeacherEntity({ ...existing.data, isActive }))
    })
  }

  async removeTeacher(raw: RemoveTeacherInput): Promise<void> {
    const { teacherId } = removeTeacherSchema.parse(raw)
    return this.baseService.atomicExecution.execute(async () => {
      await this.requireEntity(this.baseService.entities.teachers, teacherId)
      await this.baseService.entities.teachers.delete(teacherId)
    })
  }

  /** Creates or updates a teacher's class or subject assignment, keeping its original creation date. */
  async assignTeacher(raw: AssignTeacherInput): Promise<TeacherAssignment> {
    const input = assignTeacherSchema.parse(raw)
    return this.baseService.atomicExecution.execute(async () => {
      const existing = await this.baseService.entities.teacherAssignments.findById(input.id)
      return this.saveConstructed(this.baseService.entities.teacherAssignments, new TeacherAssignmentEntity({ ...input, createdAt: existing?.createdAt, updatedAt: existing ? new Date() : undefined }))
    })
  }

  async removeTeacherAssignment(raw: RemoveTeacherAssignmentInput): Promise<void> {
    const { teacherAssignmentId } = removeTeacherAssignmentSchema.parse(raw)
    return this.baseService.atomicExecution.execute(async () => {
      await this.requireEntity(this.baseService.entities.teacherAssignments, teacherAssignmentId)
      await this.baseService.entities.teacherAssignments.delete(teacherAssignmentId)
    })
  }

  /** Only a class with no pupils, subjects, lessons or other history can go; the entity check lists what blocks it. */
  async removeClassGroup(raw: RemoveClassGroupInput): Promise<void> {
    const { classGroupId } = removeClassGroupSchema.parse(raw)
    return this.baseService.atomicExecution.execute(async () => {
      await this.requireEntity(this.baseService.entities.classGroups, classGroupId)
      await this.baseService.entities.classGroups.delete(classGroupId)
    }, { lockKeys: [academicStateLock(this.baseService.actor.schoolId)] })
  }

  async registerAttachment(input: RegisterAttachmentInput): Promise<Attachment> {
    assertGenericAttachmentIsNotPortrait(input.purpose)
    return completeAttachmentUpload(this.baseService, input)
  }

  async removeAttachment({ attachmentId, id }: RemoveAttachmentInput): Promise<void> {
    return removeAttachment(this.baseService, attachmentId ?? id ?? '')
  }

  private async saveStaffAssignment(input: AssignStaffInput): Promise<StaffAssignment> {
    const assignment = await this.saveConstructed(this.baseService.entities.staffAssignments, new StaffAssignmentEntity(input))
    return assignment
  }

  private async saveConstructed<T extends { id: string }>(
    managedService: { save: (entity: T) => Promise<void> },
    entity: T,
  ): Promise<T> {
    await managedService.save(entity)
    return entity
  }

  private async requireEntity<T>(
    managedService: { findById: (id: string) => Promise<T | undefined> },
    id: string,
  ): Promise<T> {
    const entity = await managedService.findById(id)
    if (!entity) {
      denyResourceAccess()
    }
    return entity
  }
}
