import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import { Permission } from '../../edaya_backend/package/domain-core/src/index'
type Fixture = Awaited<ReturnType<typeof createCurriculumTestApp>>
export async function permissionReference({
  app,
  schoolRepositories: db,
}: Fixture) {
  const acl = app.accessControlWorkflow
  const staffId = 'deputy',
    schoolId = 'eden',
    academicYearId = 'y1'
  const person = {
    schoolId,
    id: staffId,
    firstName: 'Arthur',
    lastName: 'Reed',
    sendAccountInvitation: false,
    requestId: 'hire-deputy',
  }
  await app.setupWorkflow.registerStaffMember(person)
  const member = { staffId, academicYearId }
  const profile = {
    id: 'attendance-supervisor',
    name: 'Supervisor',
    schoolId,
    description: 'Read class lists',
    permissions: [
      Permission.CLASS_READ,
      Permission.STUDENT_READ,
      Permission.STAFF_READ,
    ],
  }
  const other = {
    id: 'class-view',
    schoolId,
    name: 'Class directory',
    permissions: [Permission.CLASS_READ],
  }
  const role = await acl.configurePermissionProfile(profile)
  const second = await acl.configurePermissionProfile(other)
  const apply = {
    ...member,
    profileId: profile.id,
    useDefaultScopes: true,
    customScopes: [],
  }
  const missing = await acl.applyStaffPermissionProfile({
    ...apply,
    previewOnly: true,
  })
  const applied = await acl.applyStaffPermissionProfile(apply)
  const targets = {
    ...member,
    scopes: [{ kind: 'class_group' as const, classGroupId: 'a' }],
  }
  const defaults = await acl.configureStaffPermissionScopeDefaults(targets)
  const secondary = {
    ...member,
    profileId: other.id,
    useDefaultScopes: false,
    customScopes: [{ kind: 'grade_level' as const, gradeLevelId: 'g0' }],
  }
  const shadowed = await acl.applyStaffPermissionProfile(secondary)
  const manual = {
    ...member,
    schoolId,
    id: 'marks-list',
    permission: Permission.GRADE_READ,
    useDefaultScopes: true,
    customScopes: [],
  }
  const assigned = await acl.assignStaffPermission(manual)
  const grants = (await db.staffPermissionAssignments.list(member)).map(
    (v) => v.data,
  )
  const order = { ...member, profileIds: [other.id, profile.id] }
  const reordered = await acl.reorderStaffPermissionProfiles(order)
  const remove = await acl.removeStaffPermission({ assignmentId: manual.id })
  const detached = await acl.removeStaffPermissionProfile({
    ...member,
    profileId: other.id,
  })
  const amended = await acl.configurePermissionProfile({
    ...profile,
    permissions: [Permission.CLASS_READ],
  })
  await app.baseService.entities.staffPermissionProfiles.delete(profile.id)
  const frozen = (await db.staffManualPermissionAssignments.list(member)).map(
    (v) => v.data,
  )
  return {
    person,
    member,
    profile,
    other,
    role,
    second,
    apply,
    missing,
    applied,
    targets,
    defaults,
    secondary,
    shadowed,
    manual,
    assigned,
    grants,
    order,
    reordered,
    remove,
    detached,
    amended,
    frozen,
  }
}
