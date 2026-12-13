use super::{Document, Value, average, items, row, s, signers, text};
mod attendance;
mod enrollment;
mod finance;
mod incidents;
mod logbook;
mod reports;
mod timetable;

impl Document<'_> {
    pub(super) fn render(&self, out: &mut String) -> Option<()> {
        match self.key {
            "class-roster.v1" | "attendance-sheet.v1" => self.roster(out),
            "class-timetable.v1" | "teacher-timetable.v1" => self.timetable(out),
            "annual-transcript.v1" => self.transcript(out),
            "report-card.v1" | "annual-report-card.v1" => self.report_card(out),
            "logbook.v1" => self.logbook(out),
            "invoice.v1"
            | "account-statement.v1"
            | "payment-reminder.v1"
            | "receipt.v1"
            | "settlement-quittance.v1" => self.finance(out),
            "convocation.v1" => self.convocation(out),
            "incident-report.v1" => self.incident(out),
            "student-id-card.v1" => (),
            "withdrawal-certificate.v1" | "schooling-certificate.v1" | "enrollment-record.v1" => {
                self.enrollment(out)
            }
            _ => return None,
        }
        Some(())
    }
}
