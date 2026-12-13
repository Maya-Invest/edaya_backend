//! Emit just the predicates requested by the caller. Values stay in the
//! same bound JSON parameter, including false, empty strings and offsets.
use edaya_platform::domain::{AuditFilter, JobsFilter};

fn page(select: &str, filters: &[(bool, &str)], order: &str) -> String {
    let mut sql = select.to_owned();
    let mut first = true;
    for &(present, predicate) in filters {
        if present {
            sql.push_str(if first { " WHERE " } else { " AND " });
            sql.push_str(predicate);
            first = false;
        }
    }
    sql.push_str(order);
    sql.push_str(" LIMIT coalesce(?1->>'$.limit',25) OFFSET ?1->>'$.offset'");
    sql
}

pub(super) fn jobs(q: &JobsFilter) -> String {
    page(
        "SELECT doc FROM job_projections",
        &[
            // A school-specific diagnostic can only belong to the failed
            // half of the view. Expose its partial index to the planner.
            (
                q.school_id.is_some(),
                "school=?1->>'$.schoolId' AND status IN ('failed','dead')",
            ),
            (q.kind.is_some(), "kind=?1->>'$.kind'"),
            (q.status.is_some(), "status=?1->>'$.status'"),
            (
                q.failure_code.is_some(),
                "failure_code=?1->>'$.failureCode'",
            ),
            (q.retryable.is_some(), "retryable=?1->>'$.retryable'"),
            (
                q.from.is_some(),
                "julianday(updated_at)>=julianday(?1->>'$.from')",
            ),
            (
                q.to.is_some(),
                "julianday(updated_at)<=julianday(?1->>'$.to')",
            ),
        ],
        // Unary + preserves the value, but prevents satisfying the sort by
        // scanning the raw timestamp index instead of seeking julianday.
        if (q.from.is_some() || q.to.is_some())
            && q.school_id.is_none()
            && q.kind.is_none()
            && q.status.is_none()
            && q.failure_code.is_none()
        {
            " ORDER BY +updated_at DESC,id"
        } else {
            " ORDER BY updated_at DESC,id"
        },
    )
}

pub(super) fn audit(q: &AuditFilter) -> String {
    page(
        "SELECT json_object('id',id,'actorId',actor,'schoolId',school,'action',action,
                 'resourceType',resource_type,'resourceId',resource_id,'reason',reason,
                 'outcome',outcome,'createdAt',created_at) AS doc FROM platform_audit",
        &[
            (q.school_id.is_some(), "school=?1->>'$.schoolId'"),
            (q.actor_id.is_some(), "actor=?1->>'$.actorId'"),
            (q.action.is_some(), "action=?1->>'$.action'"),
            (q.outcome.is_some(), "outcome=?1->>'$.outcome'"),
            (
                q.from.is_some(),
                "julianday(created_at)>=julianday(?1->>'$.from')",
            ),
            (
                q.to.is_some(),
                "julianday(created_at)<=julianday(?1->>'$.to')",
            ),
        ],
        if (q.from.is_some() || q.to.is_some())
            && q.school_id.is_none()
            && q.actor_id.is_none()
            && q.action.is_none()
            && q.outcome.is_none()
        {
            " ORDER BY +created_at DESC,id"
        } else {
            " ORDER BY created_at DESC,id"
        },
    )
}
