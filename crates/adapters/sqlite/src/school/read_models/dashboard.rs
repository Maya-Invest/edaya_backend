use crate::{Sql, Store};
use edaya_school::domain::{Error, Instant, Result};

use edaya_school::domain::read_models::dashboard::{Request, Snapshot};
use edaya_school::ports::read_models::{Access, Dashboard};
use serde_json::json;

impl<D: Sql> Dashboard for Store<D> {
    fn snapshot(&self, q: &Request, at: Instant, a: Access) -> Result<Snapshot> {
        let access = json!({
            "students":a.students.all,"studentIds":a.students.ids,"studentClasses":a.students.classes,
            "attendance":a.attendance.all,"attendanceIds":a.attendance.ids,"attendanceClasses":a.attendance.classes,
            "enrollment":a.enrollment.all,"enrollmentIds":a.enrollment.ids,"enrollmentClasses":a.enrollment.classes,
            "classes":a.classes,"staff":a.staff,"finance":a.finance,"reports":a.reports,
            "discipline":a.discipline,"assessments":a.assessments,"grades":a.grades,
            "calendar":a.calendar,"photos":a.photos,
        });
        self.query(
            include_str!("sql/dashboard.sql"),
            &[
                q.academic_year_id.as_str(),
                q.academic_period_id.as_deref().unwrap_or(""),
                &at.date_naive().to_string(),
                &at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                &access.to_string(),
            ],
        )?
        .pop()
        .ok_or(Error::Storage)
    }
}
