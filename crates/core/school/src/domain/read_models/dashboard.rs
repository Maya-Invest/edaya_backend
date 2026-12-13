use crate::domain::*;
use chrono::NaiveDate;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub school_id: SchoolId,
    pub academic_year_id: YearId,
    pub academic_period_id: Option<String>,
    pub reference_date: Option<NaiveDate>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Metrics {
    pub attendance: u64,
    pub present: u64,
    pub expected: u64,
    pub completed: u64,
    pub incidents: u64,
    pub severe: u64,
    pub overdue: u64,
}
fn percentage(done: u64, total: u64) -> Option<f64> {
    (total > 0).then(|| (1000.0 * done as f64 / total as f64).round() / 10.0)
}
#[derive(Debug, Clone, Copy, PartialOrd, Ord, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    NeedsAction,
    Watch,
    Normal,
}

impl Metrics {
    pub fn attendance_rate(&self) -> Option<f64> {
        percentage(self.present, self.attendance)
    }
    pub fn completion(&self) -> Option<f64> {
        percentage(self.completed, self.expected)
    }
    pub fn risk(&self) -> Risk {
        let attendance = self.attendance_rate().unwrap_or(100.0);
        let grading = self.completion().unwrap_or(100.0);
        if self.severe > 0 || attendance < 75.0 || grading < 60.0 || self.overdue >= 3 {
            Risk::NeedsAction
        } else if self.incidents > 0 || attendance < 90.0 || grading < 85.0 || self.overdue > 0 {
            Risk::Watch
        } else {
            Risk::Normal
        }
    }
}
#[derive(Deserialize)]
pub struct ClassSummary {
    pub id: ClassId,
    pub name: String,
    pub coordinator: Option<String>,
    #[serde(flatten)]
    pub metrics: Metrics,
}
#[derive(Deserialize, Serialize)]
pub struct Event {
    pub id: String,
    pub title: String,
    pub date: NaiveDate,
    pub kind: String,
    pub highlight: bool,
}
#[derive(Deserialize)]
pub struct Totals {
    pub students: u64,
    pub staff: u64,
    pub absent: u64,
    pub pending: u64,
    pub published: u64,
    pub published_students: u64,
    pub incomplete: u64,
    pub overdue_amount: u64,
    pub balance: u64,
    pub payments: u64,
    pub paid: u64,
    pub discipline: u64,
    pub photos: u64,
    #[serde(flatten)]
    pub metrics: Metrics,
}
#[derive(Serialize)]
pub struct Action {
    key: &'static str,
    count: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    amount: Option<u64>,
}
#[derive(Deserialize)]
pub struct Snapshot {
    pub totals: Totals,
    pub classes: Vec<ClassSummary>,
    pub events: Vec<Event>,
}
pub struct Overview {
    pub query: Request,
    pub day: NaiveDate,
    pub generated_at: Instant,
    pub snapshot: Snapshot,
}
impl Overview {
    pub fn unpublished(&self) -> Option<u64> {
        let t = &self.snapshot.totals;
        self.query
            .academic_period_id
            .as_ref()
            .map(|_| t.students.saturating_sub(t.published_students))
    }
    pub fn actions(&self) -> Vec<Action> {
        let t = &self.snapshot.totals;
        let grading = if self.query.academic_period_id.is_some() {
            t.incomplete
        } else {
            0
        };
        [
            ("overdue_fees", t.metrics.overdue, Some(t.overdue_amount)),
            (
                "unpublished_report_cards",
                self.unpublished().unwrap_or(0),
                None,
            ),
            ("pending_justifications", t.pending, None),
            ("high_severity_incidents", t.metrics.severe, None),
            ("incomplete_grading", grading, None),
            ("pending_student_photos", t.photos, None),
        ]
        .into_iter()
        .filter(|(_, n, _)| *n > 0)
        .take(5)
        .map(|(key, count, amount)| Action { key, count, amount })
        .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn risk_uses_rounded_rates_and_does_not_treat_missing_records_as_absences() {
        let mut m = Metrics::default();
        assert_eq!(m.risk(), Risk::Normal);
        assert_eq!(m.completion(), None);
        m.attendance = 20;
        m.present = 15;
        assert_eq!(m.risk(), Risk::Watch);
        m.present = 14;
        assert_eq!(m.risk(), Risk::NeedsAction);
        m.present = 18;
        assert_eq!(m.risk(), Risk::Normal);
        m.expected = 3;
        m.completed = 2;
        assert_eq!(m.completion(), Some(66.7));
        assert_eq!(m.risk(), Risk::Watch);
        m.severe = 1;
        assert_eq!(m.risk(), Risk::NeedsAction);
    }
}
