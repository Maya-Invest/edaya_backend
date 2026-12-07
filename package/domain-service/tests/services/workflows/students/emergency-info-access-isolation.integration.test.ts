import type { SchoolScopedActorMetadata } from '@edaya/authorization'
import type { GrantScope } from '@edaya/core'
import {
  ActorAssuranceLevel,
  AuthorizationError,
  COORDINATOR_PERMISSIONS,
  createS2sActorMetadata,
  createServiceStaffActorMetadata,
  createStaffActorMetadata,
  permissionRowsFromPreset,
} from '@edaya/authorization'
import {
  corePermissionDefinition,
  noOpNotificationGateway,
  Permission,
  S2sClient,
  StaffMember,
  StaffPermissionAssignment,
  StudentHealthProfile,
} from '@edaya/core'
import { afterEach, beforeEach, describe, expect, test } from 'bun:test'
import { PostgresCommandJournal } from '../../../../../adaptor-postgres/src/stores/command-journal-store'
import { seedAuthorizationRelationships } from '../../../../../adaptor-postgres/tests/support/authorization-database'
import { usePooledDatabases } from '../../../../../adaptor-postgres/tests/support/pooled-database'
import { SchoolService } from '../../../../src/services/school-service'
import { testFileStorage } from '../../../support/test-file-storage'

const { createAuthorizationDatabase, releaseDatabase } = usePooledDatabases()

const baseIdentity = {
  schoolId: 'school-a',
  subjectId: 'person-a',
  academicYearId: 'year-a',
  requestId: 'emergency-isolation',
  authenticatedAt: new Date(),
}

describe('emergency health profile access isolation', () => {
  let fixture: Awaited<ReturnType<typeof createAuthorizationDatabase>>

  beforeEach(async () => {
    fixture = await createAuthorizationDatabase()
    await seedAuthorizationRelationships(fixture.db)
    await fixture.repositories.studentHealthProfiles.save(new StudentHealthProfile({
      id: 'health-a',
      schoolId: 'school-a',
      studentId: 'student-a',
      bloodType: 'O+',
      allergies: 'Peanuts',
      emergencyProtocols: 'Call primary guardian immediately.',
    }))
    await fixture.repositories.studentHealthProfiles.save(new StudentHealthProfile({
      id: 'health-other',
      schoolId: 'school-a',
      studentId: 'student-other',
      bloodType: 'A-',
      emergencyProtocols: 'Notify nurse.',
    }))
    await fixture.repositories.studentHealthProfiles.save(new StudentHealthProfile({
      id: 'health-b',
      schoolId: 'school-b',
      studentId: 'student-b',
      bloodType: 'B+',
      emergencyProtocols: 'Foreign school protocol.',
    }))
  })

  afterEach(async () => releaseDatabase(fixture.db))

  function serviceFor(actor: SchoolScopedActorMetadata) {
    return new SchoolService({
      commandJournal: new PostgresCommandJournal(),
      actor,
      repositories: fixture.repositories,
      atomicExecution: fixture.atomic,
      notificationGateway: noOpNotificationGateway,
      fileStorage: testFileStorage,
    })
  }

  async function grantStaff(staffId: string, permission: Permission, scopes: GrantScope[]) {
    await fixture.repositories.staffPermissionAssignments.save(new StaffPermissionAssignment({
      id: `${staffId}-${permission}`,
      schoolId: 'school-a',
      academicYearId: 'year-a',
      staffId,
      permission,
      scopes,
    }))
  }

  test('catalog enforces human-only verified assurance and coordinator preset excludes health permissions', () => {
    for (const permission of [Permission.STUDENT_HEALTH_READ, Permission.STUDENT_HEALTH_UPDATE]) {
      const def = corePermissionDefinition(permission)
      expect(def.humanOnly).toBe(true)
      expect(def.serviceAccountAssignable).toBe(false)
      expect(def.s2sAccess).toBe('none')
      expect(def.minimumAssurance).toBe('verified')
      expect(def.scopePolicy).toEqual({
        mode: 'resources',
        allowedKinds: ['grade_level', 'class_group', 'student'],
        allowAll: true,
      })
    }

    expect(COORDINATOR_PERMISSIONS).not.toContain(Permission.STUDENT_HEALTH_READ)
    expect(COORDINATOR_PERMISSIONS).not.toContain(Permission.STUDENT_HEALTH_UPDATE)
  })

  test('verified emergency officer with STUDENT_HEALTH_UPDATE alone can upsert scoped student without STUDENT_READ', async () => {
    await grantStaff('staff-a', Permission.STUDENT_HEALTH_UPDATE, [{ kind: 'student', studentId: 'student-a' }])
    const officer = createStaffActorMetadata({
      ...baseIdentity,
      staffMemberId: 'staff-a',
      assuranceLevel: ActorAssuranceLevel.Verified,
    })
    const service = serviceFor(officer)

    await expect(service.baseService.entities.students.findById('student-a')).rejects.toBeInstanceOf(AuthorizationError)
    await expect(service.baseService.entities.studentHealthProfiles.list()).rejects.toBeInstanceOf(AuthorizationError)

    const updated = await service.studentWorkflow.upsertStudentHealthProfile({
      studentId: 'student-a',
      bloodType: 'O-',
      allergies: 'Peanuts, shellfish',
      emergencyProtocols: 'Call emergency services first, then guardian.',
    })
    expect(updated.id).toBe('health-a')
    expect(updated.bloodType).toBe('O-')
    expect(updated.allergies).toBe('Peanuts, shellfish')
    expect(updated.emergencyProtocols).toBe('Call emergency services first, then guardian.')

    await expect(service.studentWorkflow.upsertStudentHealthProfile({
      studentId: 'student-other',
      allergies: 'Latex',
    })).rejects.toBeInstanceOf(AuthorizationError)
    await expect(service.studentWorkflow.upsertStudentHealthProfile({
      studentId: 'student-b',
      allergies: 'Latex',
    })).rejects.toBeInstanceOf(AuthorizationError)
    await expect(service.studentWorkflow.upsertStudentHealthProfile({
      studentId: 'missing-student',
      allergies: 'Latex',
    })).rejects.toBeInstanceOf(AuthorizationError)
  })

  test('rejects standard-assurance human sessions for both emergency reads and writes', async () => {
    await grantStaff('staff-a', Permission.STUDENT_HEALTH_READ, [{ kind: 'all', grain: 'student' }])
    await grantStaff('staff-a', Permission.STUDENT_HEALTH_UPDATE, [{ kind: 'all', grain: 'student' }])

    const standardStaff = createStaffActorMetadata({
      ...baseIdentity,
      staffMemberId: 'staff-a',
      assuranceLevel: ActorAssuranceLevel.Standard,
    })
    const service = serviceFor(standardStaff)

    await expect(service.baseService.entities.studentHealthProfiles.list()).rejects.toBeInstanceOf(AuthorizationError)
    await expect(service.baseService.entities.studentHealthProfiles.findById('health-a')).rejects.toBeInstanceOf(AuthorizationError)
    await expect(service.studentWorkflow.upsertStudentHealthProfile({
      studentId: 'student-a',
      emergencyProtocols: 'Should be rejected at standard assurance',
    })).rejects.toBeInstanceOf(AuthorizationError)
  })

  test('rejects regular and elevated service accounts as well as S2S clients', async () => {
    await grantStaff('staff-a', Permission.STUDENT_HEALTH_READ, [{ kind: 'all', grain: 'student' }])
    await grantStaff('staff-a', Permission.STUDENT_HEALTH_UPDATE, [{ kind: 'all', grain: 'student' }])

    const before = (await fixture.repositories.staffMembers.findById('staff-a'))!
    for (const serviceElevated of [false, true]) {
      await fixture.repositories.staffMembers.save(new StaffMember({
        ...before.data,
        accountKind: 'service',
        identifier: undefined,
        name: serviceElevated ? 'Elevated Service' : 'Regular Service',
        shortName: 'Service',
        subjectId: undefined,
        serviceId: serviceElevated ? 'elevated-svc' : 'regular-svc',
        serviceElevated,
      }))
      const serviceActor = createServiceStaffActorMetadata({
        ...baseIdentity,
        staffMemberId: 'staff-a',
      })
      const service = serviceFor(serviceActor)
      await expect(service.baseService.entities.studentHealthProfiles.list()).rejects.toBeInstanceOf(AuthorizationError)
      await expect(service.studentWorkflow.upsertStudentHealthProfile({
        studentId: 'student-a',
        emergencyProtocols: 'Service accounts must not write health info',
      })).rejects.toBeInstanceOf(AuthorizationError)
    }

    await fixture.repositories.s2sClients.save(new S2sClient({
      id: 's2s-1',
      schoolId: 'school-a',
      clientId: 'edaya-spark',
      accessClass: 'write',
      keyPrefix: 'edaya_s2s_',
      keyHash: 'hash',
      createdBySubjectId: 'person-a',
    }))
    const s2sActor = createS2sActorMetadata({
      actorId: 's2s-1',
      clientId: 'edaya-spark',
      schoolId: 'school-a',
      requestId: 's2s-health-check',
      authenticatedAt: new Date(),
    })
    const s2sService = serviceFor(s2sActor)
    await expect(s2sService.baseService.entities.studentHealthProfiles.list()).rejects.toBeInstanceOf(AuthorizationError)
    await expect(s2sService.studentWorkflow.upsertStudentHealthProfile({
      studentId: 'student-a',
      emergencyProtocols: 'S2S clients must not write health info',
    })).rejects.toBeInstanceOf(AuthorizationError)
  })

  test('rejects coordinator preset without explicit emergency health grant while allowing scoped verified reader', async () => {
    const selections = Object.fromEntries(
      COORDINATOR_PERMISSIONS
        .filter(permission => corePermissionDefinition(permission).scopePolicy.mode === 'resources')
        .map(permission => [permission, [{ kind: 'all' as const, grain: 'class_group' as const }]]),
    )
    const rows = permissionRowsFromPreset('staff-a', 'school-a', 'year-a', COORDINATOR_PERMISSIONS, selections)
    for (const [index, row] of rows.entries()) {
      await fixture.repositories.staffPermissionAssignments.save(new StaffPermissionAssignment({
        ...row,
        id: `coord-${index}`,
      }))
    }

    const coordinator = createStaffActorMetadata({
      ...baseIdentity,
      staffMemberId: 'staff-a',
      assuranceLevel: ActorAssuranceLevel.Verified,
    })
    const service = serviceFor(coordinator)

    await expect(service.baseService.entities.studentHealthProfiles.list()).rejects.toBeInstanceOf(AuthorizationError)
    await expect(service.studentWorkflow.upsertStudentHealthProfile({
      studentId: 'student-a',
      emergencyProtocols: 'Coordinator without explicit grant',
    })).rejects.toBeInstanceOf(AuthorizationError)

    await grantStaff('staff-a', Permission.STUDENT_HEALTH_READ, [{ kind: 'student', studentId: 'student-a' }])
    expect((await service.baseService.entities.studentHealthProfiles.list()).map(row => row.id)).toEqual(['health-a'])
    expect(await service.baseService.entities.studentHealthProfiles.findById('health-other')).toBeUndefined()
    await expect(service.studentWorkflow.upsertStudentHealthProfile({
      studentId: 'student-a',
      emergencyProtocols: 'Read-only health grant cannot mutate',
    })).rejects.toBeInstanceOf(AuthorizationError)
  })
})
