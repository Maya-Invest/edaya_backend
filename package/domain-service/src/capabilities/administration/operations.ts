import { Permission } from '@edaya/core'
import { AdministrationContext } from './context'
import { accountDiagnosticRequestSchema, auditQuerySchema, diagnosticQuerySchema, retryOperationSchema, revokeAccountSessionsSchema } from './contracts'
import { invitationProjection } from './invitations'

export class OperationsAdministration extends AdministrationContext {
  /** Trusted route name only. Never retain failed request bodies or exception text. */
  async recordFailure(action: string, outcome: 'denied' | 'failed') {
    if (this.actor.kind === 'system')
      return
    const actorId = this.actor.subjectId
    await this.deps.atomic.execute(() => this.deps.store.recordFailure({ actorId, action, outcome }))
  }

  async audit(raw: unknown) {
    await this.authorize(Permission.PLATFORM_AUDIT_READ)
    return this.deps.store.audit(auditQuerySchema.parse(raw))
  }

  async diagnostics(raw: unknown) {
    await this.authorize(Permission.PLATFORM_OPERATIONS_READ)
    return this.deps.store.diagnostics(diagnosticQuerySchema.parse(raw))
  }

  async retry(raw: unknown) {
    const input = retryOperationSchema.parse(raw)
    return this.execute(input, 'platform.operation.retry', { type: 'job', id: input.id, schoolId: input.schoolId, reason: input.reason }, () => this.authorize(Permission.PLATFORM_OPERATIONS_RETRY), async () => {
      await this.policy.assertActive(input.schoolId)
      // No payload or replacement school can be supplied to a replay.
      await this.deps.store.retryJob(input.id, input.updatedAt, input.schoolId)
      return { accepted: true }
    })
  }

  async account(raw: unknown) {
    const input = accountDiagnosticRequestSchema.parse(raw)
    return this.execute(input, 'platform.account.inspect', { type: 'account-inspection', id: input.requestId }, () => this.authorize(Permission.PLATFORM_ACCOUNT_READ), async () => {
      if (!this.deps.accounts)
        throw new Error('Account administration unavailable')
      const account = await this.deps.accounts.find(input.email)
      if (!account)
        return null
      const roles = await Promise.all([this.deps.repositories.staffMembers.list({ subjectId: account.subjectId }), this.deps.repositories.teachers.list({ subjectId: account.subjectId }), this.deps.repositories.students.list({ subjectId: account.subjectId }), this.deps.repositories.guardians.list({ subjectId: account.subjectId })])
      return { ...account, linkedSchoolIds: [...new Set(roles.flat().map(role => role.schoolId))] }
    })
  }

  async revokeAccountSessions(raw: unknown) {
    const input = revokeAccountSessionsSchema.parse(raw)
    const caller = await this.authorize(Permission.PLATFORM_ACCOUNT_SESSIONS_REVOKE)
    if (!this.deps.accounts)
      throw new Error('Account administration unavailable')
    const result = await this.deps.accounts.revokeSessions({ ...input, operatorId: caller.subjectId })
    // The durable Account outbox is retried by runtime maintenance if School is unavailable.
    try {
      await this.deps.accounts.projectEvents(event => this.deps.atomic.execute(() => this.deps.store.projectAccountEvent(event)))
    }
    catch { return { ...result, auditProjectionPending: true } }
    return { ...result, auditProjectionPending: false }
  }

  async attention() {
    const { permissions } = await this.authorizeAny([Permission.PLATFORM_OPERATIONS_READ, Permission.PLATFORM_SUPPORT_READ, Permission.PLATFORM_SCHOOL_READ])
    return this.deps.store.attention({
      jobs: permissions.includes(Permission.PLATFORM_OPERATIONS_READ),
      support: permissions.includes(Permission.PLATFORM_SUPPORT_READ),
      schools: permissions.includes(Permission.PLATFORM_SCHOOL_READ),
    })
  }

  async metrics() {
    await this.authorize(Permission.PLATFORM_ANALYTICS_READ)
    const now = new Date()
    const from = new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate() - 29)).toISOString()
    const to = now.toISOString()
    let issued = 0
    let converted = 0
    let onboardingCompleted = 0
    for (let offset = 0; ; offset += 100) {
      const page = await this.deps.store.list('creation-invitation', { limit: 100, offset })
      for (const invitation of page) {
        if (invitation.createdAt < from || invitation.createdAt > to)
          continue
        issued++
        if (invitation.data.status === 'consumed') {
          converted++
          if ((await invitationProjection(this.deps, invitation)).onboardingCompleted)
            onboardingCompleted++
        }
      }
      if (page.length < 100 || page.at(-1)!.createdAt < from)
        break
    }
    return { ...await this.deps.store.usage(now), asOf: to, timeZone: 'UTC' as const, schools: await this.deps.repositories.schools.count({}), invitationCohort: { from, to, issued, converted, onboardingCompleted } }
  }
}
