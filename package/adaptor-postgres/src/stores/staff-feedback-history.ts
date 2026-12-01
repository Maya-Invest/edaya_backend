import type { StaffFeedbackHistoryBoundary, StaffFeedbackHistoryFilter, StaffFeedbackHistoryPort } from '@edaya/core'
import type { SQL } from 'drizzle-orm'
import { staffFeedbackHistoryPageSize, staffFeedbackHistoryRow } from '@edaya/core'
import { sql } from 'drizzle-orm'
import { transactionContext } from '../lib/transaction'

interface Executor { execute: (query: SQL) => Promise<{ rows: Record<string, unknown>[] }> }

export class PostgresStaffFeedbackHistory implements StaffFeedbackHistoryPort {
  constructor(private readonly db: Executor) {}

  async read(schoolId: string, filter: StaffFeedbackHistoryFilter, page?: { after?: StaffFeedbackHistoryBoundary }) {
    const db = (transactionContext.getStore() as Executor | undefined) ?? this.db
    const q = filter.q?.trim().toLowerCase()
    const boundary = page?.after
    const result = await db.execute(sql`with campaigns as (
      select
        c.id,
        c.title,
        coalesce(c.template_snapshot->>'title', t.title, '') as template_title,
        coalesce((c.template_snapshot->>'allowComment')::boolean, t.allow_comment, false) as allow_comment,
        c.status,
        c.academic_year_id,
        c.academic_period_id,
        c.opens_at,
        c.closes_at,
        c.published_at,
        c.created_at
      from family_feedback_campaigns c
      left join family_feedback_templates t on t.id = c.template_id and t.school_id = c.school_id
      where c.school_id = ${schoolId}
        ${filter.academicYearId ? sql`and c.academic_year_id = ${filter.academicYearId}` : sql``}
        ${filter.status ? sql`and c.status = ${filter.status}` : sql``}
    ),
    matching as (
      select * from campaigns c
      ${q
        ? sql`where strpos(lower(translate(c.title, 'ÀÂÄÆÇÉÈÊËÎÏÔÖŒÙÛÜŸ', 'àâäæçéèêëîïôöœùûüÿ')), ${q}) > 0
            or strpos(lower(translate(c.template_title, 'ÀÂÄÆÇÉÈÊËÎÏÔÖŒÙÛÜŸ', 'àâäæçéèêëîïôöœùûüÿ')), ${q}) > 0
            or strpos(c.status, ${q}) > 0`
        : sql``}
    ),
    selected as (
      select * from matching
      ${boundary ? sql`where (created_at, id) < (${boundary.createdAt}::timestamp, ${boundary.id})` : sql``}
      order by created_at desc, id desc
      ${page ? sql`limit ${staffFeedbackHistoryPageSize + 1}` : sql``}
    ),
    class_counts as (
      select campaign_id, count(*)::int as cnt
      from family_feedback_campaign_classes
      where school_id = ${schoolId} and campaign_id in (select id from selected)
      group by campaign_id
    ),
    target_counts as (
      select campaign_id, count(*)::int as cnt
      from family_feedback_targets
      where school_id = ${schoolId} and campaign_id in (select id from selected)
      group by campaign_id
    ),
    slot_counts as (
      select
        campaign_id,
        count(*)::int as eligible_cnt,
        count(*) filter (where status = 'completed')::int as completed_cnt
      from family_feedback_slots
      where school_id = ${schoolId} and campaign_id in (select id from selected)
      group by campaign_id
    ),
    displayed as (
      select
        c.id,
        c.title,
        c.template_title as "templateTitle",
        c.allow_comment as "allowComment",
        c.status,
        c.academic_year_id as "academicYearId",
        c.academic_period_id as "academicPeriodId",
        coalesce(cc.cnt, 0)::int as "classCount",
        coalesce(tc.cnt, 0)::int as "targetCount",
        coalesce(sc.eligible_cnt, 0)::int as "eligibleSlotCount",
        coalesce(sc.completed_cnt, 0)::int as "completedSlotCount",
        to_char(c.opens_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') as "opensAt",
        to_char(c.closes_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') as "closesAt",
        to_char(c.published_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') as "publishedAt",
        to_char(c.created_at, 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') as "createdAt",
        c.created_at as sort_date
      from selected c
      left join class_counts cc on cc.campaign_id = c.id
      left join target_counts tc on tc.campaign_id = c.id
      left join slot_counts sc on sc.campaign_id = c.id
    )
    select d.* ${page ? sql`, totals.total from (select count(*)::int as total from matching) totals left join displayed d on true` : sql`from displayed d`}
    order by d.sort_date desc, d.id desc`)

    const rows = result.rows.filter(({ id }) => id !== null)
    const visible = page ? rows.slice(0, staffFeedbackHistoryPageSize) : rows
    const { id, createdAt } = visible.at(-1) ?? {}
    const { total } = result.rows[0] ?? {}
    return {
      items: visible.map(row => staffFeedbackHistoryRow.parse(row)),
      total: page ? Number(total ?? 0) : rows.length,
      next: page && rows.length > visible.length ? { id: String(id), createdAt: String(createdAt) } : null,
    }
  }
}
