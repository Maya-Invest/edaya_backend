//! Keep the count independent of the offset. Only selected IDs cross the
//! driver boundary, and only those IDs need the full records.
use super::ledger::VISIBLE;
use crate::{Sql, Store, common::encode, school::read_models::records::year_grants};
use edaya_school::{
    domain::{
        Error, Instant, Result,
        documents::iso,
        finance::{Allocation, Filter},
    },
    ports::{
        finance::{BillingRow, Page, PaymentRow},
        read_models::YearScopes,
    },
};
use serde_json::json;

const NAME: &str = "(s.doc->>'$.firstName')||' '||(s.doc->>'$.lastName')";
const PLACEMENT: &str = " LEFT JOIN enrollments placement ON placement.student=r.student
    AND placement.status='active' AND placement.doc->>'$.academicYearId'=r.year";

// Only filter and sort keys are projected here. The response always uses
// Charge::net, remaining and overdue. Read the charge itself, as dashboard
// projections may lag or be missing.
const NET: &str = "CASE WHEN r.doc->>'$.cancelledAt' IS NOT NULL THEN 0 ELSE
    max(0,(r.doc->>'$.expectedAmount')-(r.doc->>'$.adjustmentAmount')-(r.doc->>'$.waiverAmount')) END";
const APPLIED: &str = "r.doc->>'$.allocatedAmount'";

pub(super) fn billing(
    repo: &Store<impl Sql>,
    scope: &YearScopes,
    q: &Filter,
    at: Instant,
) -> Result<Page<BillingRow>> {
    let remaining = format!("max(0,({NET})-({APPLIED}))");
    let order = match q.sort.as_deref() {
        Some("student") => NAME,
        Some("status") => "r.doc->>'$.status'",
        Some("label") => "r.doc->>'$.label'",
        Some("net") => NET,
        Some("applied") => APPLIED,
        Some("remaining") => &remaining,
        _ => "r.doc->>'$.dueDate'",
    };
    let mut source = String::from("fee_charges r");
    if q.fee_id.is_some() {
        source.push_str(" JOIN fee_enrollments f ON f.id=r.enrollment AND f.student=r.student AND f.year=r.year");
    }
    let mut args = json!(q);
    let mut source = candidates(source, q, "r");
    if q.fee_id.is_some() {
        source.push_str(" AND f.fee=?2->>'$.feeId'");
    }
    if q.charge_id.is_some() {
        source.push_str(" AND r.id=?2->>'$.chargeId'");
    }
    if q.due_from.is_some() {
        source.push_str(" AND substr(r.doc->>'$.dueDate',1,10)>=?2->>'$.dueFrom'");
    }
    if q.due_to.is_some() {
        source.push_str(" AND substr(r.doc->>'$.dueDate',1,10)<=?2->>'$.dueTo'");
    }
    if matches!(q.due.as_deref(), Some("overdue" | "outstanding")) {
        source.push_str(&format!(" AND {remaining}>0"));
    }
    if q.due.as_deref() == Some("overdue") {
        // The oldest installments consume allocations first. Some past-due
        // amount remains exactly when their total exceeds the allocation.
        // Stored dates have millisecond precision. A sub-ms clock must also
        // include an installment at the beginning of the same millisecond.
        args["at"] = json!(iso(at));
        let before = if at.timestamp_subsec_nanos().is_multiple_of(1_000_000) {
            "<"
        } else {
            "<="
        };
        source.push_str(&format!(
            " AND (SELECT sum(part.value->>'$.expectedAmount')
            FROM json_each(r.doc,'$.installments') part
            WHERE part.value->>'$.dueDate' {before} ?2->>'$.at') > ({APPLIED})"
        ));
    }
    let selection = Selection {
        source,
        id: "r.id",
        order,
        text: "r.doc->>'$.label'",
    };
    let (total, ids) = select(repo, scope, q, selection, args)?;
    let details = format!(
        "SELECT json_array(json(r.doc),json(a.doc),f.fee,{NAME},placement.class) AS doc
        FROM json_each(?1) page JOIN fee_charges r ON r.id=page.value
        JOIN students s ON s.id=r.student {PLACEMENT}
        LEFT JOIN fee_accounts a ON a.student=r.student AND a.year=r.year
        LEFT JOIN fee_enrollments f ON f.id=r.enrollment AND f.student=r.student AND f.year=r.year
        ORDER BY page.key"
    );
    let rows = repo
        .query(&details, &[&encode(&ids)?])?
        .into_iter()
        .map(|(charge, account, service, name, class)| BillingRow {
            charge,
            account,
            service,
            name,
            class,
        })
        .collect();
    Ok(Page { total, rows })
}

pub(super) fn payments(
    repo: &Store<impl Sql>,
    scope: &YearScopes,
    q: &Filter,
) -> Result<Page<PaymentRow>> {
    // The account determines the student's visibility, just as in ledger().
    let mut source = candidates(
        "fee_accounts r JOIN fee_payments p ON p.account=r.id".into(),
        q,
        "p",
    );
    if q.payment_id.is_some() {
        source.push_str(" AND p.id=?2->>'$.paymentId'");
    }
    let selection = Selection {
        source,
        id: "p.id",
        order: match q.sort.as_deref() {
            Some("student") => NAME,
            Some("status") => "p.doc->>'$.status'",
            Some("amount") => "p.doc->>'$.amount'",
            _ => "p.doc->>'$.paymentDate'",
        },
        text: "p.doc->>'$.reference'",
    };
    let (total, ids) = select(repo, scope, q, selection, json!(q))?;
    let page = encode(&ids)?;
    let details = format!(
        "SELECT json_array(json(p.doc),r.student,{NAME},placement.class) AS doc
        FROM json_each(?1) page JOIN fee_payments p ON p.id=page.value
        JOIN fee_accounts r ON r.id=p.account
        JOIN students s ON s.id=r.student {PLACEMENT}
        ORDER BY page.key"
    );
    let mut rows: Vec<_> = repo
        .query(&details, &[&page])?
        .into_iter()
        .map(|(payment, student, name, class)| PaymentRow {
            payment,
            student,
            name,
            class,
            allocations: Vec::new(),
        })
        .collect();

    // Fetch reversals by the allocation they undo, even if they do not carry
    // the original payment ID. School decides which allocations remain active.
    // Unary + removes TEXT affinity so SQLite can seek reversed_settlement.
    let allocations = "SELECT json_array(page.key,json(a.doc),json(undo.doc)) AS doc
        FROM json_each(?1) page JOIN fee_payments p ON p.id=page.value
        JOIN fee_allocations a ON a.doc->>'$.causedByPaymentId'=page.value AND a.account=p.account
        LEFT JOIN fee_allocations undo ON undo.doc->>'$.reversesAllocationId'=+a.id AND undo.account=a.account
        WHERE a.doc->>'$.kind'='settle'";
    for (index, allocation, undo) in
        repo.query::<(usize, Allocation, Option<Allocation>)>(allocations, &[&page])?
    {
        let row = rows.get_mut(index).ok_or(Error::Storage)?;
        row.allocations.push(allocation);
        row.allocations.extend(undo);
    }
    Ok(Page { total, rows })
}

fn candidates(mut source: String, q: &Filter, record: &str) -> String {
    if q.search.is_some() || q.sort.as_deref() == Some("student") {
        source.push_str(" JOIN students s ON s.id=r.student");
    }
    if q.class_group_id.is_some() {
        source.push_str(PLACEMENT);
    }
    source.push_str(VISIBLE);
    if q.student_id.is_some() {
        source.push_str(" AND r.student=?2->>'$.studentId'");
    }
    if q.class_group_id.is_some() {
        source.push_str(" AND placement.class=?2->>'$.classGroupId'");
    }
    if q.status.is_some() {
        source.push_str(&format!(" AND {record}.doc->>'$.status'=?2->>'$.status'"));
    }
    source
}

struct Selection<'a> {
    source: String,
    id: &'static str,
    order: &'a str,
    text: &'static str,
}

fn select(
    repo: &Store<impl Sql>,
    scope: &YearScopes,
    q: &Filter,
    selection: Selection<'_>,
    mut args: serde_json::Value,
) -> Result<(usize, Vec<String>)> {
    let grants = encode(&year_grants(scope))?;
    let Selection {
        mut source,
        id,
        order,
        text,
    } = selection;
    if let Some(needle) = q
        .search
        .as_ref()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
    {
        // SQLite lower() is ASCII-only. Names already have a Rust search key.
        // Only search requests read additional strings, one per distinct
        // non-ASCII candidate label or payment reference, never the associated documents.
        let unicode = format!(
            "SELECT DISTINCT {text} AS doc FROM {source}
            AND ?2 IS NOT NULL AND length(cast({text} AS blob))>length({text})"
        );
        let mut matches = repo.0.documents(&unicode, &[&grants, &encode(&args)?])?;
        matches.retain(|s| s.to_lowercase().contains(&needle));
        args["search"] = json!(needle);
        args["matches"] = json!(matches);
        source.push_str(&format!(
            " AND (instr(s.name_key,?2->>'$.search') OR instr(lower({text}),?2->>'$.search')
            OR {text} IN (SELECT value FROM json_each(?2,'$.matches')))"
        ));
    }
    let dir = if q.direction.as_deref() == Some("asc") {
        "ASC"
    } else {
        "DESC"
    };
    args["limit"] = json!(q.page_limit()?);
    args["offset"] = json!(q.offset.unwrap_or_default().min(i64::MAX as usize));
    let sql = format!(
        "WITH finance_matches AS MATERIALIZED (
        SELECT {id} AS id, {order} AS sort_key FROM {source}
    ) SELECT json_array((SELECT count(*) FROM finance_matches), json_group_array(id)) AS doc FROM (
        SELECT id FROM finance_matches ORDER BY sort_key {dir} NULLS LAST,id
        LIMIT ?2->>'$.limit' OFFSET ?2->>'$.offset'
    )"
    );
    repo.query(&sql, &[&grants, &encode(&args)?])?
        .pop()
        .ok_or(Error::Storage)
}
