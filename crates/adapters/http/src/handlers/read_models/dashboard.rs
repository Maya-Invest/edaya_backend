use crate::{SchoolStore, request::body};
use edaya_school::domain::read_models::dashboard::Overview;
use edaya_school::{
    domain::{Instant, Result, access::authorization::Actor},
    services::read_models::dashboard,
};
use serde_json::{Value, json};

pub(super) fn overview(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    Ok(response(dashboard::overview(
        repo,
        actor,
        body(input)?,
        now,
    )?))
}

fn response(v: Overview) -> Value {
    let t = &v.snapshot.totals;
    let m = &t.metrics;
    let in_period = v.query.academic_period_id.is_some();
    let published = in_period.then_some(t.published);
    let incomplete = in_period.then_some(t.incomplete);
    let rows = v
        .snapshot
        .classes
        .iter()
        .map(|c| {
            json!({
                "classGroupId": c.id,
                "className": c.name,
                "coordinatorName": c.coordinator,
                "attendanceRateToday": c.metrics.attendance_rate(),
                "gradingCompletionPercent": c.metrics.completion(),
                "openIncidentCount": c.metrics.incidents,
                "overdueFeeCount": c.metrics.overdue,
                "riskLevel": c.metrics.risk()
            })
        })
        .collect::<Vec<_>>();
    json!({
        "schoolId": v.query.school_id,
        "academicYearId": v.query.academic_year_id,
        "academicPeriodId": v.query.academic_period_id,
        "referenceDate": v.day,
        "generatedAt": v.generated_at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "kpis": {
            "studentCount": t.students,
            "staffCount": t.staff,
            "overdueFeeCount": m.overdue,
            "overdueFeeAmount": t.overdue_amount,
            "publishedReportCardCount": published,
            "unpublishedReportCardCount": v.unpublished(),
            "attendanceRateToday": m.attendance_rate(),
            "absencesToday": t.absent,
            "openIncidentCount": m.incidents,
            "highSeverityIncidentCount": m.severe,
            "pendingJustificationCount": t.pending,
            "incompleteGradingClassCount": incomplete
        },
        "actionItems": v.actions(),
        "upcoming": v.snapshot.events,
        "classRiskRows": rows,
        "areaHealth": {
            "students": {
                "attendanceRateToday": m.attendance_rate(),
                "absencesToday": t.absent,
                "pendingJustifications": t.pending
            },
            "academics": {
                "gradingCompletionPercent": m.completion(),
                "publishedReportCards": published,
                "totalReportCards": in_period.then_some(t.students),
                "incompleteGradingClassCount": incomplete
            },
            "finance": {
                "overdueAmount": t.overdue_amount,
                "studentsWithBalance": t.balance,
                "recentPaymentCount": t.payments,
                "recentPaymentAmount": t.paid
            },
            "schoolLife": {
                "openIncidentCount": m.incidents,
                "highSeverityIncidentCount": m.severe,
                "unresolvedDisciplineCount": t.discipline
            }
        }
    })
}
