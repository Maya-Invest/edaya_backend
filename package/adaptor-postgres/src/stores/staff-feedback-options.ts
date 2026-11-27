import type { StaffFeedbackOptionScopes, StaffFeedbackOptionsInput, StaffFeedbackOptionsPort } from '@edaya/core'
import type { SQL } from 'drizzle-orm'
import { feedbackClassGroupChoice, feedbackTemplateChoice } from '@edaya/core'
import { sql } from 'drizzle-orm'
import { compileResourceAccess } from '../lib/resource-access-scope'
import { transactionContext } from '../lib/transaction'
import * as tables from '../postgres-schema'

interface Executor { execute: (query: SQL) => Promise<{ rows: Record<string, unknown>[] }> }

const tableByScopeKey = {
  classGroups: tables.classGroups,
  classSubjects: tables.classSubjects,
  teacherAssignments: tables.teacherAssignments,
  teachers: tables.teachers,
  enrollments: tables.studentClassEnrollments,
} as const

export function visibleFeedbackLabels(scopes: StaffFeedbackOptionScopes, resource: keyof StaffFeedbackOptionScopes) {
  const table = tableByScopeKey[resource]
  const scope = scopes[resource]
  return sql`select * from ${table} where ${scope ? compileResourceAccess(table, scope) : sql`false`}`
}

export class PostgresStaffFeedbackOptions implements StaffFeedbackOptionsPort {
  constructor(private readonly db: Executor) {}

  async page(schoolId: string, input: StaffFeedbackOptionsInput, scopes: StaffFeedbackOptionScopes) {
    const db = (transactionContext.getStore() as Executor | undefined) ?? this.db
    const query = input.q?.trim()
    const visible = (resource: keyof StaffFeedbackOptionScopes) => visibleFeedbackLabels(scopes, resource)

    const loadTemplates = async () => {
      const result = await db.execute(sql`
        select t.id, t.title, t.description,
          jsonb_array_length(t.questions)::int as "questionCount",
          t.allow_comment as "allowComment",
          t.is_default as "isDefault"
        from family_feedback_templates t
        where t.school_id = ${schoolId} and t.archived_at is null
        ${query ? sql`and strpos(lower(t.title), lower(${query})) > 0` : sql``}
        order by t.is_default desc, t.title asc, t.id asc
      `)
      return result.rows.map(row => feedbackTemplateChoice.parse(row))
    }

    const loadClassGroups = async () => {
      if (!scopes.classGroups)
        return []
      const result = await db.execute(sql`
        with visible_classes as (
          select g.id, g.name, g.grade_level_id
          from (${visible('classGroups')}) g
          where g.school_id = ${schoolId} and g.academic_year_id = ${input.academicYearId}
          ${query ? sql`and strpos(lower(g.name), lower(${query})) > 0` : sql``}
        ),
        target_counts as (
          select cs.class_group_id, count(distinct ta.id)::int as cnt
          from class_subjects cs
          join teacher_assignments ta on ta.class_subject_id = cs.id
            and ta.academic_year_id = ${input.academicYearId}
            and ta.kind = 'subject'
            and ta.status = 'active'
          join teachers t on t.id = ta.teacher_id
            and t.school_id = ${schoolId}
            and t.is_active = true
          where cs.is_offered = true
            and cs.class_group_id in (select id from visible_classes)
          group by cs.class_group_id
        ),
        student_counts as (
          select e.class_group_id, count(distinct e.student_id)::int as cnt
          from student_class_enrollments e
          where e.academic_year_id = ${input.academicYearId}
            and e.status = 'active'
            and e.class_group_id in (select id from visible_classes)
          group by e.class_group_id
        )
        select g.id, g.name, g.grade_level_id as "gradeLevelId",
          coalesce(tc.cnt, 0)::int as "subjectTeacherCount",
          coalesce(sc.cnt, 0)::int as "activeStudentCount"
        from visible_classes g
        left join target_counts tc on tc.class_group_id = g.id
        left join student_counts sc on sc.class_group_id = g.id
        order by g.name asc, g.id asc
      `)
      return result.rows.map(row => feedbackClassGroupChoice.parse(row))
    }

    const [templates, classGroups] = await Promise.all([loadTemplates(), loadClassGroups()])
    return { templates, classGroups }
  }
}
