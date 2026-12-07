import type { TeacherFeedbackSelection, TeacherFeedbackSummariesPort } from '@edaya/core'
import type { SQL } from 'drizzle-orm'
import { teacherFeedbackSummary } from '@edaya/core'
import { sql } from 'drizzle-orm'
import { transactionContext } from '../lib/transaction'

interface Executor { execute: (query: SQL) => Promise<{ rows: Record<string, unknown>[] }> }

export class PostgresTeacherFeedbackSummaries implements TeacherFeedbackSummariesPort {
  constructor(private readonly db: Executor) {}

  async list(schoolId: string, teacherId: string, selection: TeacherFeedbackSelection) {
    const db = (transactionContext.getStore() as Executor | undefined) ?? this.db
    const result = await db.execute(sql`
      select
        tgt.id as "targetId",
        c.id as "campaignId",
        c.title as "campaignTitle",
        c.academic_year_id as "academicYearId",
        c.academic_period_id as "academicPeriodId",
        tgt.class_group_id as "classGroupId",
        tgt.class_subject_id as "classSubjectId",
        tgt.class_name_snapshot as "className",
        tgt.subject_name_snapshot as "subjectName",
        (s.payload->>'eligibleSlotCount')::int as "eligibleSlotCount",
        (s.payload->>'completedSlotCount')::int as "completedSlotCount",
        (s.payload->>'responseRate')::double precision as "responseRate",
        (s.payload->>'overallSuppressed')::boolean as "overallSuppressed",
        case when (s.payload->>'overallSuppressed')::boolean = false then s.payload->>'themes' end as themes,
        to_char(s.published_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') as "publishedAt"
      from family_feedback_snapshots s
      join family_feedback_targets tgt on tgt.id = s.target_id and tgt.school_id = s.school_id
      join family_feedback_campaigns c on c.id = tgt.campaign_id and c.school_id = tgt.school_id
      join teachers t on t.id = tgt.teacher_id and t.school_id = tgt.school_id and t.is_active
      where s.school_id = ${schoolId}
        and tgt.teacher_id = ${teacherId}
        and c.status = 'published'
        ${selection.academicYearId ? sql`and c.academic_year_id = ${selection.academicYearId}` : sql``}
        ${selection.classGroupId ? sql`and tgt.class_group_id = ${selection.classGroupId}` : sql``}
        ${selection.classSubjectId ? sql`and tgt.class_subject_id = ${selection.classSubjectId}` : sql``}
      order by s.published_at desc, tgt.id asc`)
    return result.rows.map(row => teacherFeedbackSummary.parse(row))
  }
}
