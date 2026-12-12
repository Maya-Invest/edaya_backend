import { support } from './support'
import { integrations } from './integrations'
import { adminNotices } from './notifications'
import assert from 'node:assert/strict'
import { listPermissionCatalog } from '../../edaya_backend/package/domain-authorization/src/index'
import { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
import { createPlatformTransport } from '../../edaya_frontend/apps/webadmin/src/lib/api/platform-transport'

export async function verifyAdmin(
  origin: string,
  token: (sub: string) => string,
) {
  function adminClient(sub: string, extra: Record<string, string> = {}) {
    const transport = createPlatformTransport((path, init) =>
      fetch(origin + path, {
        ...init,
        headers: {
          ...init?.headers,
          Authorization: 'Bearer ' + token(sub),
          ...extra,
        },
      }),
    )
    return createSchoolClient(transport)
  }
  const platform = (sub: string, extra: Record<string, string> = {}) =>
    adminClient(sub, extra).platformUsers
  const op = platform('admin')
  assert.equal((await op.me()).actorId, 'op-admin')
  const directory = await op.listSchools({ limit: 1 })
  assert.equal(directory.total, 3)
  assert.equal(directory.items[0].id, 'other')
  assert.ok(!('organization' in directory.items[0]))
  assert.equal(
    (await op.listSchools({ offset: 1, limit: 1 })).items[0].id,
    'paused',
  )
  assert.equal((await op.listSchools({ offset: 50 })).total, 3)
  assert.equal((await op.listSchools({ organizationId: null })).total, 2)
  assert.equal((await op.listSchools({ active: false })).items[0].id, 'paused')
  const query = { search: 'ÉCOLE', active: true, organizationId: 'org' }
  const labelled = await op.listSchoolsWithOrganizations(query)
  const { organization, ...tenant } = labelled.items[0]
  assert.equal(labelled.total, 1)
  assert.equal(tenant.id, 'eden')
  assert.deepEqual(tenant, (await op.listSchools(query)).items[0])
  assert.deepEqual(
    organization,
    (await op.listOrganizations({ ids: ['org'] })).items[0],
  )
  assert.equal(organization.name, 'Schools')
  assert.deepEqual(tenant.effective.notifications, {
    enabled: ['email'],
    preferred: null,
  })
  assert.equal(tenant.effective.spark, false)
  assert.equal(tenant.effective.teacherCodes, true)
  assert.equal(
    (await op.lookupSchools({ id: 'eden' })).items[0].name,
    'École Eden',
  )
  await assert.rejects(op.listSchools({ limit: 101 }), { status: 400 })
  const dashboard = await op.getPlatformOverview({})
  const metrics = await op.getMetrics({})
  assert.equal(dashboard.metrics.schools, 3)
  assert.equal(metrics.schools, 3)
  assert.equal(metrics.coverageStart, null)
  assert.equal(metrics.timeZone, 'UTC')
  assert.equal(dashboard.metrics.invitationCohort.to, dashboard.metrics.asOf)
  assert.deepEqual(dashboard.attention, {
    schools: 1,
    jobs: null,
    support: null,
  })
  assert.deepEqual(await op.getAttention({}), dashboard.attention)
  assert.equal((await op.getDeliveryTrend({ days: 7 })).daily.length, 7)
  assert.equal((await op.getDeliveryTrend({ days: 30 })).daily.length, 30)
  const limited = platform('limited')
  await adminNotices(op, limited)
  assert.equal((await limited.listSchools({})).total, 3)
  await assert.rejects(limited.listSchoolsWithOrganizations({}), {
    status: 403,
  })
  await assert.rejects(limited.getMetrics({}), { status: 403 })
  await assert.rejects(limited.getPlatformOverview({}), { status: 403 })
  await assert.rejects(limited.getDeliveryTrend({ days: 7 }), { status: 403 })
  const none = platform('none')
  await assert.rejects(none.getAttention({}), { status: 403 })
  await assert.rejects(none.listSchools({}), { status: 403 })
  await assert.rejects(none.getMetrics({}), { status: 403 })
  await assert.rejects(platform('disabled').me(), { status: 401 })
  await assert.rejects(platform('owner').me(), { status: 401 })
  await assert.rejects(platform('admin', { 'X-School-Id': 'eden' }).me(), {
    status: 403,
  })
  const permissions =
    await adminClient('admin').authorization.permissionCatalog()
  assert.deepEqual(permissions.items, listPermissionCatalog())
  await assert.rejects(limited.list(), { status: 403 })
  await assert.rejects(limited.getSettings({}), { status: 403 })
  const initial = await op.getSettings({})
  const { revision, initializedAt, ...settings } = initial
  assert.equal(revision, 2)
  const update = {
    revision,
    requestId: crypto.randomUUID(),
    settings: { ...settings, profilePhotoMaxBytes: 524288, notifyPush: false },
    reason: 'Change upload and notification policy',
  }
  await assert.rejects(limited.updateSettings(update), { status: 403 })
  const changed = await op.updateSettings(update)
  assert.equal(changed.revision, revision + 1)
  assert.equal(changed.initializedAt, initializedAt)
  assert.deepEqual(await op.updateSettings(update), changed)
  assert.deepEqual(await op.getSettings({}), changed)
  await assert.rejects(
    op.updateSettings({ ...update, reason: 'Changed payload' }),
    { status: 409 },
  )
  await assert.rejects(
    op.updateSettings({ ...update, requestId: crypto.randomUUID() }),
    { status: 409 },
  )
  await assert.rejects(
    op.updateSettings({
      ...update,
      revision: changed.revision,
      requestId: crypto.randomUUID(),
      settings: { ...settings, sparkEnabled: !settings.sparkEnabled },
    }),
    { status: 409 },
  )
  const conflict = (code: string) => (e: unknown) => {
    assert.ok(e && typeof e === 'object' && 'status' in e && 'body' in e)
    assert.equal(e.status, 409)
    assert.equal((e.body as { code: string }).code, code)
    return true
  }
  const auditor = platform('auditor')
  await integrations(auditor, limited)
  const inspect = {
    email: 'revoke-me@example.test',
    requestId: 'account-diagnostics',
  }
  await assert.rejects(limited.inspectAccount(inspect), { status: 403 })
  const activeAccount = await auditor.inspectAccount(inspect)
  assert.ok(activeAccount)
  assert.equal(activeAccount.status, 'active')
  assert.equal(activeAccount.activeSessions, 1)
  assert.equal(activeAccount.totpEnabled, false)
  assert.deepEqual(activeAccount.linkedSchoolIds, [])
  assert.equal(
    await auditor.inspectAccount({
      requestId: 'unknown',
      email: 'no-account@example.test',
    }),
    null,
  )
  const linked = await auditor.inspectAccount({
    requestId: 'family-account',
    email: 'TEST-user@example.com',
  })
  assert.deepEqual(linked?.linkedSchoolIds, ['eden'])
  await assert.rejects(
    auditor.inspectAccount({ ...inspect, email: 'test-user@example.com' }),
    conflict('COMMAND_REPLAY_CONFLICT'),
  )
  const logout = {
    requestId: 'revoke-sessions',
    subjectId: activeAccount.subjectId,
    reason: 'Requested session reset',
  }
  await assert.rejects(limited.revokeAccountSessions(logout), { status: 403 })
  const pending = await auditor.revokeAccountSessions(logout)
  assert.equal(pending.auditProjectionPending, true)
  const replay = await auditor.revokeAccountSessions(logout)
  assert.deepEqual(replay, {
    eventId: pending.eventId,
    auditProjectionPending: false,
  })
  assert.deepEqual(await auditor.revokeAccountSessions(logout), replay)
  await assert.rejects(
    auditor.revokeAccountSessions({ ...logout, reason: 'Changed request' }),
    conflict('ACCOUNT_COMMAND_CONFLICT'),
  )
  assert.deepEqual(await auditor.inspectAccount(inspect), activeAccount)
  assert.equal(
    (await auditor.inspectAccount({ ...inspect, requestId: 'updated' }))
      ?.activeSessions,
    0,
  )
  const audit = await auditor.listActivity({
    action: 'platform.account.sessions-revoked',
  })
  assert.equal(audit.items.length, 1)
  assert.equal(audit.items[0].reason, logout.reason)
  assert.equal(audit.items[0].resourceId, logout.subjectId)
  console.log(
    'PASS Admin account inspection, stale membership exclusion, session revocation, failed audit projection and recovery',
  )
  await assert.rejects(limited.listActivity({}), { status: 403 })
  await assert.rejects(limited.listOperations({}), { status: 403 })
  const denied = await auditor.listActivity({
    actorId: 'limited',
    action: 'administration.updateSettings',
    outcome: 'denied',
  })
  assert.equal(denied.items.length, 1)
  assert.equal(denied.items[0].reason, null)
  const recent = await auditor.listActivity({
    actorId: 'admin',
    action: 'platform.settings.update',
    outcome: 'succeeded',
  })
  assert.equal(recent.items.length, 1)
  assert.equal(recent.items[0].reason, update.reason)
  assert.equal(recent.items[0].resourceId, 'system')
  const jobs = await auditor.listOperations({
    schoolId: 'eden',
    retryable: true,
    from: '2026-10-01T00:00:00.000Z',
  })
  assert.equal(jobs.items.length, 1)
  const job = jobs.items[0]
  assert.equal(job.id, 'render-1')
  assert.equal(job.attempts, 3)
  assert.equal((await auditor.getAttention({})).jobs, 1)
  assert.deepEqual(
    (
      await auditor.listOperations({
        kind: 'document.render',
        retryable: false,
        limit: 1,
        offset: 1,
      })
    ).items.map((r) => r.id),
    ['unknown-result'],
  )
  const retry = {
    requestId: 'retry-1',
    id: job.id,
    updatedAt: job.updatedAt,
    reason: 'Resume failed document rendering',
    schoolId: 'eden',
  }
  await assert.rejects(limited.retryOperation(retry), { status: 403 })
  await assert.rejects(
    auditor.retryOperation({ ...retry, id: 'unknown-result' }),
    conflict('OPERATION_RETRY_UNAVAILABLE'),
  )
  await assert.rejects(
    auditor.retryOperation({ ...retry, updatedAt: '2026-10-30T00:00:00Z' }),
    conflict('OPERATION_RETRY_UNAVAILABLE'),
  )
  await assert.rejects(
    auditor.retryOperation({
      ...retry,
      id: 'disabled-school',
      schoolId: 'paused',
    }),
    conflict('SCHOOL_SUSPENDED'),
  )
  await assert.rejects(
    auditor.retryOperation({ ...retry, schoolId: 'other' }),
    conflict('OPERATION_RETRY_UNAVAILABLE'),
  )
  const pair = await Promise.all([
    auditor.retryOperation(retry),
    auditor.retryOperation(retry),
  ])
  assert.deepEqual(pair, [{ accepted: true }, { accepted: true }])
  await assert.rejects(
    auditor.retryOperation({ ...retry, reason: 'Altered intent' }),
    conflict('COMMAND_REPLAY_CONFLICT'),
  )
  await assert.rejects(
    auditor.retryOperation({ ...retry, requestId: 'fresh' }),
    conflict('OPERATION_RETRY_UNAVAILABLE'),
  )
  assert.equal((await auditor.getAttention({})).jobs, 0)
  assert.deepEqual(
    (await auditor.listOperations({ retryable: true })).items,
    [],
  )
  const activity = await auditor.listActivity({
    action: 'platform.operation.retry',
    schoolId: 'eden',
    outcome: 'succeeded',
    actorId: 'auditor',
  })
  assert.equal(activity.items.length, 1)
  assert.equal(activity.items[0].action, 'platform.operation.retry')
  assert.equal(activity.items[0].resourceId, 'render-1')
  assert.equal(activity.items[0].reason, retry.reason)
  console.log(
    'PASS Admin activity filters, failed operations, uncertain results, stale retries and single audit after replay',
  )
  const effective = (await op.listSchools(query)).items[0].effective
  assert.deepEqual(effective.allowedChannels, ['email'])
  assert.equal(effective.profilePhotoMaxBytes, 524288)
  const createOperator = {
    requestId: 'delegate',
    email: 'REVOKE-ME@example.test',
    permissions: [
      'PLATFORM_SCHOOL_READ' as const,
      'PLATFORM_SCHOOL_READ' as const,
    ],
  }
  await assert.rejects(limited.create(createOperator), { status: 403 })
  await assert.rejects(
    op.create({ ...createOperator, email: 'no-account@example.test' }),
    conflict('PLATFORM_IDENTITY_REQUIRED'),
  )
  await assert.rejects(
    op.create({ ...createOperator, permissions: ['PLATFORM_SUPPORT_ACCESS'] }),
    { status: 403 },
  )
  const [added, duplicate] = await Promise.all([
    op.create(createOperator),
    op.create(createOperator),
  ])
  assert.deepEqual(duplicate, added)
  assert.deepEqual(added.permissions, ['PLATFORM_SCHOOL_READ'])
  assert.equal(added.subjectId, activeAccount.subjectId)
  assert.equal(added.createdBySubjectId, 'admin')
  assert.equal(added.revision, 1)
  assert.equal(added.email, 'revoke-me@example.test')
  await assert.rejects(
    op.create({ ...createOperator, requestId: 'second' }),
    conflict('PLATFORM_USER_SUBJECT_CONFLICT'),
  )
  assert.equal((await platform(added.subjectId).listSchools({})).total, 3)
  assert.equal(
    (await auditor.listActivity({ action: 'platform.operator.create' })).items
      .length,
    1,
  )
  const target = (await op.list()).find((user) => user.subjectId === 'none')
  assert.ok(target)
  const grant = {
    requestId: crypto.randomUUID(),
    revision: target.revision,
    id: target.id,
    active: true,
    permissions: ['PLATFORM_ANALYTICS_READ'],
    reason: 'Temporary analytics coverage',
  }
  await assert.rejects(op.updateOperator({ ...grant, id: 'op-admin' }), {
    status: 409,
  })
  await assert.rejects(
    op.updateOperator({ ...grant, permissions: ['PLATFORM_SUPPORT_ACCESS'] }),
    { status: 403 },
  )
  const approved = await op.updateOperator(grant)
  assert.equal(approved.revision, 2)
  assert.deepEqual(await op.updateOperator(grant), approved)
  assert.equal((await none.getMetrics({})).schools, 3)
  await assert.rejects(
    op.updateOperator({ ...grant, requestId: crypto.randomUUID() }),
    { status: 409 },
  )
  const disabled = await op.deactivate(
    { id: target.id },
    {
      requestId: crypto.randomUUID(),
      revision: approved.revision,
      reason: 'Coverage ended',
    },
  )
  assert.equal(disabled.isActive, false)
  await assert.rejects(none.getMetrics({}), { status: 401 })
  console.log(
    'PASS permission catalog, settings revision, effective policy, operator grant, deactivation and replay',
  )
  console.log(
    'PASS Admin web transport, directory, organization and dashboard switch variants, delivery trends and grant denials',
  )
  return { op, auditor, limited }
}

export async function verifyPolicy(
  { op, auditor, limited }: Awaited<ReturnType<typeof verifyAdmin>>,
  staff: ReturnType<typeof createSchoolClient>,
  teacher: ReturnType<typeof createSchoolClient>,
) {
  const duringSuspension = await support(auditor, limited, staff, teacher)
  const group = {
    name: 'New Schools',
    phone: null,
    address: null,
    email: null,
    archived: false,
  }
  const request = {
    id: 'second',
    requestId: crypto.randomUUID(),
    revision: 0,
    organization: group,
  }
  const created = await op.saveOrganization(request)
  assert.equal(created.revision, 1)
  assert.deepEqual(await op.saveOrganization(request), created)
  assert.deepEqual(
    (await op.listOrganizations({ search: 'new schools' })).items,
    [created],
  )
  const start = await staff.authorization.schoolCapabilities({})
  assert.equal(start.profilePhotoMaxBytes, 524288)
  const suspension = {
    requestId: crypto.randomUUID(),
    schoolId: 'eden',
    active: false,
    revision: start.revision,
    organizationId: created.id,
    reason: 'Temporary closure',
  }
  const locked = await op.updateSchool(suspension)
  await assert.rejects(staff.authorization.schoolPreferences({}), {
    code: 'SCHOOL_SUSPENDED',
  })
  await duringSuspension()
  assert.equal(locked.policy.active, false)
  assert.deepEqual(await op.updateSchool(suspension), locked)
  assert.deepEqual(
    await staff.authorization.schoolCapabilities({}),
    locked.effective,
  )
  await assert.rejects(staff.entities.students.list({}), {
    status: 403,
    code: 'SCHOOL_SUSPENDED',
  })
  assert.ok((await staff.authorization.profiles()).profiles.length > 0)
  const archive = {
    ...request,
    revision: created.revision,
    requestId: crypto.randomUUID(),
    organization: { ...group, archived: true },
  }
  await assert.rejects(op.saveOrganization(archive), { status: 409 })
  const restored = await op.updateSchool({
    ...suspension,
    requestId: crypto.randomUUID(),
    reason: 'School reopened',
    active: true,
    organizationId: 'org',
    revision: locked.revision,
  })
  assert.deepEqual(
    await staff.authorization.schoolCapabilities({}),
    restored.effective,
  )
  assert.equal((await staff.entities.students.count({})).count, 3)
  assert.equal((await op.saveOrganization(archive)).archived, true)
  await assert.rejects(
    op.updateSchool({
      ...suspension,
      revision: restored.revision,
      requestId: crypto.randomUUID(),
    }),
    { status: 409 },
  )
  assert.deepEqual(
    await staff.authorization.schoolCapabilities({}),
    restored.effective,
  )
  const owner = staff.authorization
  await assert.rejects(teacher.authorization.schoolPreferences({}), {
    status: 403,
  })
  const current = await owner.schoolPreferences({})
  assert.deepEqual(current.effective, restored.effective)
  const requestId = crypto.randomUUID()
  const edit = {
    requestId,
    revision: current.revision,
    preferences: {
      ...current.preferences,
      teacherCodes: false,
      automaticInvitations: false,
    },
  }
  const invalid = {
    ...edit,
    requestId: crypto.randomUUID(),
    preferences: {
      ...edit.preferences,
      notifications: {
        enabled: ['email' as const],
        preferred: 'email' as const,
      },
    },
  }
  await assert.rejects(owner.updateSchoolPreferences(invalid), {
    code: 'INVALID_NOTIFICATION_CHANNELS',
  })
  const changed = await owner.updateSchoolPreferences(edit)
  assert.equal(changed.effective.teacherCodes, false)
  assert.equal(changed.effective.automaticInvitations, false)
  assert.equal(changed.revision, current.revision + 1)
  assert.deepEqual(changed, await owner.updateSchoolPreferences(edit))
  await assert.rejects(
    owner.updateSchoolPreferences({ ...edit, requestId: crypto.randomUUID() }),
    { code: 'ADMIN_REVISION_CONFLICT' },
  )
  await assert.rejects(
    owner.updateSchoolPreferences({
      ...edit,
      preferences: current.preferences,
    }),
    { code: 'COMMAND_REPLAY_CONFLICT' },
  )
  const reset = await owner.updateSchoolPreferences({
    requestId: crypto.randomUUID(),
    revision: changed.revision,
    preferences: current.preferences,
  })
  assert.deepEqual(reset.preferences, current.preferences)
  assert.deepEqual(reset.effective, await owner.schoolCapabilities({}))
  assert.deepEqual(reset, await owner.schoolPreferences({}))
  console.log(
    'PASS school channel locks, preference inheritance, conflict, replay and effective policy refresh',
  )
  console.log(
    'PASS organization assignment, archive guards, suspension and restoration with a live Staff session',
  )
}
