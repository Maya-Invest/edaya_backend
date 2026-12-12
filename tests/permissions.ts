import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>

async function read(set: any, row: any) {
  const filter = { id: row.id }
  assert.deepEqual(await set.get(row.id), row)
  assert.deepEqual(await set.one(filter), row)
  assert.deepEqual(await set.count(filter), { count: 1 })
  assert.deepEqual(await set.list(filter), [row])
}
function entity({ resolution, ...row }: any) {
  assert.ok(resolution)
  return row
}

export async function verifyPermissions(
  staff: Client,
  teacher: Client,
  guardian: Client,
  r: any,
) {
  const c = staff.commands,
    e = staff.entities
  const map = new Map<string, string>()
  function compare(actual: any, expected: any, generated = false) {
    if (generated) {
      assert.match(actual.id, /^[a-f0-9-]{36}$/)
      assert.ok(![...map.values()].includes(actual.id))
      map.set(expected.id, actual.id)
    }
    function normalize(value: any) {
      return JSON.parse(
        JSON.stringify(value, (key, v) => {
          if (key === 'bindings' && Array.isArray(v))
            return [...v].sort((a, b) => a.sortOrder - b.sortOrder)
          if (key === 'createdAt' || key === 'updatedAt') {
            assert.ok(Number.isFinite(Date.parse(v)))
            return 'instant'
          }
          if (typeof v === 'string')
            for (const [a, b] of map) v = v.replaceAll(a, b)
          return v
        }),
      )
    }
    assert.deepEqual(normalize(actual), normalize(expected))
  }
  await assert.rejects(teacher.commands.configurePermissionProfile(r.profile), {
    status: 403,
  })
  await assert.rejects(guardian.entities.staffPermissionProfiles.list({}), {
    status: 403,
  })
  await c.registerStaffMember(r.person)
  const role = await c.configurePermissionProfile(r.profile)
  compare(role, r.role)
  await read(e.staffPermissionProfiles, entity(role))
  compare(await c.configurePermissionProfile(r.other), r.second)
  compare(
    await c.applyStaffPermissionProfile({ ...r.apply, previewOnly: true }),
    r.missing,
    true,
  )
  assert.deepEqual(await e.staffPermissionProfileBindings.list(r.member), [])
  assert.deepEqual(await e.staffPermissionAssignments.list(r.member), [])
  const binding = await c.applyStaffPermissionProfile(r.apply)
  compare(binding, r.applied, true)
  await read(e.staffPermissionProfileBindings, entity(binding))
  const invalidScope = { kind: 'class_group' as const, classGroupId: 'missing' }
  await assert.rejects(
    c.configureStaffPermissionScopeDefaults({
      ...r.member,
      scopes: [invalidScope],
    }),
    { code: 'PERMISSION_SCOPE_TARGET_INVALID' },
  )
  assert.deepEqual(await e.staffPermissionScopeDefaults.list(r.member), [])
  const defaults = await c.configureStaffPermissionScopeDefaults(r.targets)
  compare(defaults, r.defaults, true)
  await read(e.staffPermissionScopeDefaults, entity(defaults))
  compare(await c.applyStaffPermissionProfile(r.secondary), r.shadowed, true)
  const assigned = await c.assignStaffPermission(r.manual)
  compare(assigned, r.assigned)
  await read(e.staffManualPermissionAssignments, entity(assigned))
  await assert.rejects(
    c.assignStaffPermission({
      ...r.manual,
      id: 'duplicate',
      permission: 'CLASS_READ',
    }),
    { code: 'PROFILE_GRANT_DUPLICATE' },
  )
  await assert.rejects(
    c.assignStaffPermission({ ...r.manual, id: 'mpg:' + r.manual.id }),
    { code: 'PROFILE_BOUND_GRANT_LOCKED' },
  )
  const grants = await e.staffPermissionAssignments.list(r.member)
  assert.equal(grants.length, r.grants.length)
  for (const g of grants)
    compare(
      g,
      r.grants.find((v: any) => v.permission === g.permission),
    )
  await read(e.staffPermissionAssignments, grants[0])
  const items = grants.map(({ permission, scopes }) => ({ permission, scopes }))
  const academicYearId = r.member.academicYearId
  const labels = await staff.authorization.scopeRender({
    academicYearId,
    items,
  })
  assert.deepEqual(
    labels.items,
    items.map(({ permission, scopes }) => ({
      permission,
      scopes: scopes.map((scope) => ({
        scope,
        label: scope.kind === 'school' ? 'School' : 'Class A',
        missing: false,
      })),
    })),
  )
  const scopes = [
    ...r.targets.scopes,
    invalidScope,
    { kind: 'grade_level', gradeLevelId: 'g0' },
    {
      kind: 'subject',
      gradeLevelId: 'g0',
      subjectId: 'literature',
      classGroupId: 'a',
    },
    { kind: 'subject', gradeLevelId: 'g1', subjectId: 'literature' },
    { kind: 'all', grain: 'class_group' },
  ]
  const names = [
    'Class A',
    null,
    'Level 1',
    'Level 1 / Literature / Class A',
    null,
    'All class group resources',
  ]
  const rendered = await staff.authorization.scopeSelectionsRender({
    academicYearId,
    scopes,
  })
  assert.deepEqual(
    rendered.scopes,
    scopes.map((scope, i) => ({
      scope,
      label: names[i] ?? 'Unavailable resource',
      missing: !names[i],
    })),
  )
  await assert.rejects(
    c.reorderStaffPermissionProfiles({
      ...r.member,
      profileIds: [r.profile.id, r.profile.id],
    }),
    { code: 'PERMISSION_PROFILE_REORDER_MISMATCH' },
  )
  compare(await c.reorderStaffPermissionProfiles(r.order), r.reordered)
  compare(
    await c.removeStaffPermission({ assignmentId: r.manual.id }),
    r.remove,
  )
  compare(
    await c.removeStaffPermissionProfile({
      ...r.member,
      profileId: r.other.id,
    }),
    r.detached,
  )
  const change = { ...r.profile, permissions: ['CLASS_READ' as const] }
  compare(
    await c.configurePermissionProfile({ ...change, previewOnly: true }),
    r.amended,
  )
  assert.deepEqual(await e.staffPermissionProfiles.get(role.id), entity(role))
  compare(await c.configurePermissionProfile(change), r.amended)
  await e.staffPermissionProfiles.delete({ id: r.profile.id })
  const frozen = await e.staffManualPermissionAssignments.list(r.member)
  compare(frozen, r.frozen)
  assert.deepEqual(
    (await e.staffPermissionAssignments.list(r.member)).map(
      (g) => g.sourceManualAssignmentId,
    ),
    [frozen[0]!.id],
  )
  await c.removeStaffPermission({ assignmentId: frozen[0]!.id })
  await e.staffPermissionProfiles.batchDelete({ ids: [r.other.id] })
  assert.deepEqual(await e.staffPermissionAssignments.list(r.member), [])
  await c.removeStaffMember({ staffId: r.person.id })
  console.log(
    'PASS Staff grants, previews, scope labels, ordering, revocation and frozen grants compared with the dev service',
  )
}
