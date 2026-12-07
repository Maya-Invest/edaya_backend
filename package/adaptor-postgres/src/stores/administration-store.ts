import type { AdministrationKind, AdministrationRecord, AdministrationRecords, AdministrationStore, PlatformAuditEntry, PlatformOutboxEntry } from '@edaya/service'
import type { SQL } from 'drizzle-orm'
import { BusinessRuleViolationError } from '@edaya/core'
import { sql } from 'drizzle-orm'
import { transactionContext } from '../lib/transaction'

interface Database { execute: (query: SQL) => Promise<unknown> }
type RecordRow<K extends AdministrationKind> = Omit<AdministrationRecord<K>, 'createdAt' | 'updatedAt'> & { createdAt: Date | string, updatedAt: Date | string }
function record<K extends AdministrationKind>(row: RecordRow<K>): AdministrationRecord<K> {
  return { ...row, createdAt: new Date(row.createdAt).toISOString(), updatedAt: new Date(row.updatedAt).toISOString() }
}
const unresolved = sql`data->>'status' IN ('open','in-progress','waiting-for-school')`
const schoolDirectory = sql`FROM schools s LEFT JOIN administration_records p ON p.kind='school' AND p.id=s.id`
const activeSchool = sql`coalesce((p.data->>'active')::boolean,true)`
const eligibleJob = sql`status IN ('failed','dead') AND version=1 AND kind IN ('school-import.execute','document.preview','document.render','grading.recalculate') AND coalesce(failure_code,'') NOT LIKE '%UNCERTAIN%' AND NOT EXISTS (SELECT 1 FROM administration_records p WHERE p.kind='school' AND p.id=command_outbox.school_id AND NOT ${activeSchool})`
export class PostgresAdministrationStore implements AdministrationStore {
  constructor(private readonly db: Database) {}
  private async query<T>(query: SQL, write = false): Promise<T[]> {
    const tx = transactionContext.getStore() as Database | undefined
    if (write && !tx)
      throw new Error('Administration writes require a transaction')
    const result = await (tx ?? this.db).execute(query)
    return (Array.isArray(result) ? result : (result as { rows: T[] }).rows) as T[]
  }

  async get<K extends AdministrationKind>(kind: K, id: string) {
    const [row] = await this.query<RecordRow<K>>(sql`SELECT id, revision, school_id AS "schoolId", data, created_at AS "createdAt", updated_at AS "updatedAt" FROM administration_records WHERE kind = ${kind} AND id = ${id}`)
    return row ? record(row) : undefined
  }

  async list<K extends AdministrationKind>(kind: K, input: { schoolId?: string, offset?: number, limit?: number, search?: string, unresolved?: boolean } = {}) {
    const school = input.schoolId === undefined ? sql`` : sql`AND school_id = ${input.schoolId}`
    const search = input.search ? sql`AND strpos(lower(concat_ws(' ',id,data->>'name',data->>'email',data->>'subject',school_id)),lower(${input.search})) > 0` : sql``
    const rows = await this.query<RecordRow<K>>(sql`SELECT id, revision, school_id AS "schoolId", data, created_at AS "createdAt", updated_at AS "updatedAt" FROM administration_records WHERE kind = ${kind} ${school} ${search} ${input.unresolved ? sql`AND ${unresolved}` : sql``} ORDER BY created_at DESC, id LIMIT ${input.limit ?? 100} OFFSET ${input.offset ?? 0}`)
    return rows.map(row => record(row))
  }

  async put<K extends AdministrationKind>(kind: K, id: string, data: AdministrationRecords[K], expectedRevision: number, schoolId?: string) {
    const rows = expectedRevision === 0
      ? await this.query<RecordRow<K>>(sql`INSERT INTO administration_records(kind,id,school_id,revision,data) VALUES (${kind},${id},${schoolId ?? null},1,${JSON.stringify(data)}::jsonb) ON CONFLICT DO NOTHING RETURNING id, revision, school_id AS "schoolId", data, created_at AS "createdAt", updated_at AS "updatedAt"`, true)
      : await this.query<RecordRow<K>>(sql`UPDATE administration_records SET data = ${JSON.stringify(data)}::jsonb, school_id = ${schoolId ?? null}, revision = revision + 1, updated_at = NOW() WHERE kind = ${kind} AND id = ${id} AND revision = ${expectedRevision} RETURNING id, revision, school_id AS "schoolId", data, created_at AS "createdAt", updated_at AS "updatedAt"`, true)
    if (!rows[0])
      throw new BusinessRuleViolationError('ADMIN_REVISION_CONFLICT', 'This record changed. Reload before saving.')
    return record(rows[0])
  }

  async findInvitation(hash: string) {
    const [row] = await this.query<RecordRow<'creation-invitation' | 'ownership-transfer'>>(sql`SELECT id, revision, school_id AS "schoolId", data, created_at AS "createdAt", updated_at AS "updatedAt" FROM administration_records WHERE kind IN ('creation-invitation','ownership-transfer') AND data->>'tokenHash' = ${hash}`)
    return row ? record(row) : undefined
  }

  async audit(input: Parameters<AdministrationStore['audit']>[0]) {
    const filters = [sql`TRUE`]
    if (input.schoolId)
      filters.push(sql`school_id = ${input.schoolId}`)
    if (input.actorId)
      filters.push(sql`caller_id = ${input.actorId}`)
    if (input.action)
      filters.push(sql`event = ${input.action}`)
    if (input.outcome)
      filters.push(sql`outcome = ${input.outcome}`)
    if (input.from)
      filters.push(sql`created_at >= ${input.from}::timestamptz`)
    if (input.to)
      filters.push(sql`created_at <= ${input.to}::timestamptz`)
    const rows = await this.query<Omit<PlatformAuditEntry, 'createdAt'> & { createdAt: Date }>(sql`SELECT id, caller_id AS "actorId", school_id AS "schoolId", event AS action, resource_type AS "resourceType", resource_id AS "resourceId", reason, outcome, created_at AS "createdAt" FROM platform_command_audit WHERE ${sql.join(filters, sql` AND `)} ORDER BY created_at DESC, id LIMIT ${input.limit} OFFSET ${input.offset}`)
    return rows.map(row => ({ ...row, createdAt: new Date(row.createdAt).toISOString() }))
  }

  async projectAccountEvent(input: Parameters<AdministrationStore['projectAccountEvent']>[0]) {
    await this.query(sql`INSERT INTO platform_command_audit (id, source_event_id, caller_id, event, resource_type, resource_id, reason, created_at) VALUES (${crypto.randomUUID()}, ${input.id}, ${input.actorId}, ${input.action}, 'account', ${input.resourceId}, ${input.reason}, ${input.createdAt}::timestamptz) ON CONFLICT(source_event_id) DO NOTHING`, true)
  }

  async recordFailure(input: { actorId: string, action: string, outcome: 'denied' | 'failed' }) {
    await this.query(sql`INSERT INTO platform_command_audit(id,caller_id,event,resource_type,resource_id,outcome) VALUES (${crypto.randomUUID()},${input.actorId},${input.action},'administration-route',${input.action},${input.outcome})`, true)
  }

  async directory(input: Parameters<AdministrationStore['directory']>[0]) {
    const scope = sql`${schoolDirectory} WHERE true
      ${input.id ? sql`AND s.id=${input.id}` : sql``}
      ${input.organizationId !== undefined ? sql`AND p.data->>'organizationId' IS NOT DISTINCT FROM ${input.organizationId}::text` : sql``}
      ${input.active !== undefined ? sql`AND ${activeSchool}=${input.active}` : sql``}
      ${input.search ? sql`AND strpos(lower(concat_ws(' ',s.name,s.short_name,s.id)),lower(${input.search})) > 0` : sql``}`
    const items = await this.query<Awaited<ReturnType<AdministrationStore['directory']>>['items'][number]>(sql`SELECT s.id,s.name,s.short_name AS "shortName",s.city,s.country ${scope} ORDER BY lower(s.name),s.id LIMIT ${input.limit} OFFSET ${input.offset}`)
    const [count] = await this.query<{ total: number }>(sql`SELECT count(*)::int AS total ${scope}`)
    return { items, total: count!.total, offset: input.offset }
  }

  async attention(input: Parameters<AdministrationStore['attention']>[0]) {
    const [row] = await this.query<Awaited<ReturnType<AdministrationStore['attention']>>>(sql`SELECT
      ${input.jobs ? sql`(SELECT count(*)::int FROM command_outbox WHERE ${eligibleJob})` : sql`NULL`} AS jobs,
      ${input.support ? sql`(SELECT count(*)::int FROM administration_records WHERE kind='support-case' AND ${unresolved})` : sql`NULL`} AS support,
      ${input.schools ? sql`(SELECT count(*)::int ${schoolDirectory} WHERE NOT ${activeSchool})` : sql`NULL`} AS schools`)
    return row!
  }

  async diagnostics(input: Parameters<AdministrationStore['diagnostics']>[0]) {
    const rows = await this.query<{ id: string, schoolId: string | null, kind: string, status: string, attempts: number, failureCode: string | null, updatedAt: Date, retryable: boolean }>(sql`
      SELECT * FROM (SELECT id,school_id AS "schoolId",kind,status,attempts,failure_code AS "failureCode",updated_at AS "updatedAt",
        (${eligibleJob}) AS retryable
      FROM command_outbox WHERE status IN ('failed','dead') ${input.schoolId ? sql`AND school_id=${input.schoolId}` : sql``}
      UNION ALL SELECT id,NULL AS "schoolId",kind,CASE WHEN available_at='infinity' THEN 'uncertain' ELSE 'pending' END AS status,attempts,failure_code AS "failureCode",created_at AS "updatedAt",false AS retryable
      FROM platform_command_outbox WHERE completed_at IS NULL ${input.schoolId ? sql`AND FALSE` : sql``}
      ) jobs WHERE true
      ${input.kind ? sql`AND kind=${input.kind}` : sql``}
      ${input.status ? sql`AND status=${input.status}` : sql``}
      ${input.failureCode ? sql`AND "failureCode"=${input.failureCode}` : sql``}
      ${input.retryable !== undefined ? sql`AND retryable=${input.retryable}` : sql``}
      ${input.from ? sql`AND "updatedAt">=${input.from}::timestamptz` : sql``}
      ${input.to ? sql`AND "updatedAt"<=${input.to}::timestamptz` : sql``}
      ORDER BY "updatedAt" DESC,id LIMIT ${input.limit} OFFSET ${input.offset}`)
    return rows.map(row => ({ ...row, updatedAt: new Date(row.updatedAt).toISOString() }))
  }

  async retryJob(id: string, updatedAt: string, schoolId: string) {
    const rows = await this.query(sql`UPDATE command_outbox SET status='pending',attempts=0,next_attempt_at=NOW(),lease_id=NULL,lease_expires_at=NULL,failure_code=NULL,updated_at=NOW()
      WHERE id=${id} AND school_id=${schoolId} AND updated_at=${updatedAt}::timestamptz AND version=1 AND status IN ('failed','dead') AND kind IN ('school-import.execute','document.preview','document.render','grading.recalculate') AND coalesce(failure_code,'') NOT LIKE '%UNCERTAIN%' RETURNING id`, true)
    if (!rows.length)
      throw new BusinessRuleViolationError('OPERATION_RETRY_UNAVAILABLE', 'Reload the operation; only eligible failed work can be retried')
  }

  async pendingOutbox(limit: number) {
    // Claim before external I/O. A process loss leaves an uncertain delivery, never an automatic duplicate.
    return this.query<PlatformOutboxEntry>(sql`UPDATE platform_command_outbox SET available_at = 'infinity', attempts = attempts + 1, failure_code = 'DELIVERY_UNCERTAIN' WHERE id IN (SELECT id FROM platform_command_outbox WHERE completed_at IS NULL AND available_at <= NOW() ORDER BY created_at LIMIT ${limit} FOR UPDATE SKIP LOCKED) RETURNING id, kind, version, resource_type AS "resourceType", resource_id AS "resourceId", attempts`, true)
  }

  async markOutbox(id: string, result: 'completed' | 'uncertain' | 'retry', failureCode?: string) {
    await this.query(sql`UPDATE platform_command_outbox SET completed_at = ${result === 'completed' ? new Date() : null}, available_at = ${result === 'retry' ? sql`NOW() + INTERVAL '1 minute'` : sql`'infinity'::timestamptz`}, failure_code = ${failureCode ?? null}, attempts = attempts - ${result === 'retry' ? 1 : 0} WHERE id = ${id}`, true)
  }

  async recordIntegrationUsage(id: string, succeeded: boolean, at: Date) {
    await this.query(sql`UPDATE s2s_clients SET last_used_at=${at},request_count=request_count+1,failure_count=failure_count+${succeeded ? 0 : 1},last_failure_at=CASE WHEN ${succeeded} THEN last_failure_at ELSE ${at} END WHERE id=${id}`, true)
  }

  async recordUsage(schoolId: string, actorKind: 'human' | 'machine', at: Date) {
    await this.query(sql`INSERT INTO platform_usage_daily(school_id,day,actor_kind,requests) VALUES (${schoolId},${at.toISOString().slice(0, 10)}::date,${actorKind},1) ON CONFLICT(school_id,day,actor_kind) DO UPDATE SET requests = platform_usage_daily.requests + 1`, true)
  }

  async usage(at: Date) {
    const [row] = await this.query<{ coverageStart: string | null, humanActive7: number, humanActive30: number, machineRequests30: number }>(sql`SELECT MIN(day)::text AS "coverageStart", COUNT(DISTINCT school_id) FILTER (WHERE actor_kind = 'human' AND day >= ${at.toISOString().slice(0, 10)}::date - 6)::int AS "humanActive7", COUNT(DISTINCT school_id) FILTER (WHERE actor_kind = 'human' AND day >= ${at.toISOString().slice(0, 10)}::date - 29)::int AS "humanActive30", COALESCE(SUM(requests) FILTER (WHERE actor_kind = 'machine' AND day >= ${at.toISOString().slice(0, 10)}::date - 29),0)::int AS "machineRequests30" FROM platform_usage_daily`)
    return row!
  }
}
