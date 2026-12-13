use super::*;

impl Actor {
    pub fn can_manage_asset(&self) -> bool {
        self.profile.kind == Kind::Staff && self.school_grant("SCHOOL_LIFECYCLE_MANAGE")
    }
    pub fn file_owner(&self, kind: &str, id: &str, published: bool) -> bool {
        let staff = self.profile.kind == Kind::Staff;
        let own = self.profile.actor_id.as_str() == id;
        match kind {
            "staff" => {
                staff
                    && (own
                        || self.school_grant("STAFF_MANAGE")
                        || published && self.school_grant("STAFF_READ"))
            }
            "teacher" => {
                own && self.profile.kind == Kind::Teacher
                    || staff
                        && (self.school_grant("ACCESS_CONTROL_MANAGE")
                            || published && self.school_grant("STAFF_READ"))
            }
            "guardian" => {
                own && self.profile.kind == Kind::Guardian
                    || staff
                        && (self.school_grant("PARENT_MANAGE")
                            || published && self.school_grant("PARENT_READ"))
            }
            _ => false,
        }
    }
}
impl Actor {
    pub fn document(&self, v: &documents::Projection, class: Option<&Class>, issue: bool) -> bool {
        let p = self.profile();
        if p.kind == Kind::Guardian {
            return !issue
                && v.status == "ready"
                && v.student_id
                    .as_ref()
                    .is_some_and(|id| self.require_child(id).is_ok());
        }
        if p.kind == Kind::Student || p.kind == Kind::Teacher && !issue && v.status != "ready" {
            return false;
        }
        let permitted = |perm: &str| {
            self.school_for_year(perm, &v.academic_year_id)
                || class.is_some_and(|c| {
                    self.class_access(perm, c)
                        || v.student_id
                            .as_ref()
                            .is_some_and(|id| self.report_access(perm, c, id))
                })
        };
        if v.template_key == "teacher-timetable.v1" {
            return if p.kind == Kind::Teacher {
                v.source_id == p.actor_id.as_str() && self.year() == Some(&v.academic_year_id)
            } else {
                permitted("TIMETABLE_READ")
            };
        }
        match v.template_key.as_str() {
            "class-roster.v1" => permitted("CLASS_READ"),
            "class-timetable.v1" => permitted("TIMETABLE_READ"),
            "attendance-sheet.v1" => permitted("ATTENDANCE_READ"),
            "logbook.v1" => permitted("CLASS_LOGBOOK_READ"),
            "report-card.v1" | "annual-report-card.v1" => {
                p.kind == Kind::Staff
                    && (permitted("REPORT_CARD_EXPORT") || !issue && permitted("REPORT_CARD_READ"))
            }
            "annual-transcript.v1" => p.kind == Kind::Staff && permitted("REPORT_CARD_READ"),
            "incident-report.v1" => p.kind == Kind::Staff && permitted("DISCIPLINE_READ"),
            "invoice.v1" | "receipt.v1" | "settlement-quittance.v1" | "payment-reminder.v1" => {
                p.kind == Kind::Staff && permitted("PAYMENT_READ")
            }
            "account-statement.v1" => p.kind == Kind::Staff && permitted("FINANCIAL_REPORT_READ"),
            _ => {
                p.kind == Kind::Staff
                    && ["ENROLLMENT_READ", "STUDENT_MANAGE", "STUDENT_READ"]
                        .iter()
                        .any(|k| permitted(k))
            }
        }
    }
}
