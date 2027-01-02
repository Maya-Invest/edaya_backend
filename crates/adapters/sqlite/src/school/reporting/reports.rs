use crate::school::receipts::Receipt;
use crate::{Sql, Store, common::encode};
use edaya_school::domain::{academics::catalog::Period, *};
use serde::Serialize;

use edaya_school::domain::reporting::results::{Attendance, Report};
use edaya_school::ports::reporting::{Command, Reports};

fn key(p: &Profile, cmd: Command<'_>) -> Result<Receipt> {
    match cmd {
        Command::Comment(c) => Receipt::new(
            p,
            if c.sections.is_some() {
                "writeReportCardSectionComments"
            } else {
                "writeHomeroomReportComment"
            },
            &c.request_id,
            c,
        ),
        Command::Publish(c) => {
            let request = if let Some(rev) = c.reviewed_grading_revision {
                format!(
                    "{}:grading:{rev}:{}",
                    c.id,
                    c.reviewed_draft_version.unwrap_or_default()
                )
            } else {
                c.id.clone()
            };
            Receipt::new(p, "publishReportCardResult", &request, c)
        }
    }
}

impl<D: Sql> Reports for Store<D> {
    fn report(&self, id: &str) -> Result<Option<Report>> {
        Ok(self
            .query("SELECT doc FROM report_cards WHERE id=?", &[id])?
            .pop())
    }
    fn report_rows(&self, classes: &[ClassId], period: Option<&str>) -> Result<Vec<Report>> {
        self.query("SELECT doc FROM report_cards WHERE class IN(SELECT value FROM json_each(?1)) AND (?2='' OR period=?2) ORDER BY id",&[&encode(&classes)?,period.unwrap_or_default()])
    }
    fn ranking_rows(&self, class: &ClassId, period: Option<&str>) -> Result<Vec<Report>> {
        self.query(
            "SELECT doc FROM report_cards
             WHERE coalesce(doc->>'$.revisedDraft.classGroupId',class)=?1
               AND (?2='' OR period=?2) ORDER BY id",
            &[class.as_str(), period.unwrap_or_default()],
        )
    }
    fn store_report(&self, row: &Report) -> Result<()> {
        self.0.execute("INSERT INTO report_cards(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])?;
        self.0.execute("INSERT INTO dashboard_reports(id,period,student,published) VALUES(?,?,?,?) ON CONFLICT(id) DO UPDATE SET published=excluded.published",&[&row.id,&row.period_id,row.student_id.as_str(),if row.published(){"1"}else{"0"}])
    }
    fn report_attendance(&self, student: &StudentId, periods: &[Period]) -> Result<Attendance> {
        let (present_count,absence_count,excused_absence_count,late_count):(u32,u32,u32,u32)=self.query("SELECT json_array(
count(*) FILTER(WHERE m.doc->>'$.status'='present'),
count(*) FILTER(WHERE m.doc->>'$.status'='absent'),
count(*) FILTER(WHERE m.doc->>'$.status'='absent' AND m.doc->>'$.justificationStatus'='excused'),
count(*) FILTER(WHERE m.doc->>'$.status'='late')) AS doc
FROM attendance_marks m JOIN attendance_sheets sh ON m.sheet=sh.id WHERE m.student=? AND EXISTS(SELECT 1 FROM json_each(?) r WHERE date(sh.day) BETWEEN date(r.value->>'$.startDate') AND date(r.value->>'$.endDate'))",&[student.as_str(),&encode(&periods)?])?.pop().ok_or(Error::Storage)?;
        let total = present_count + absence_count + late_count;
        Ok(Attendance {
            present_count,
            absence_count,
            excused_absence_count,
            late_count,
            total,
            attendance_rate: if total > 0 {
                present_count as f64 / total as f64
            } else {
                0.
            },
        })
    }
    fn prior_report_command(&self, p: &Profile, c: Command<'_>) -> Result<Option<String>> {
        key(p, c)?.read(self)
    }
    fn record_report_command(
        &self,
        p: &Profile,
        c: Command<'_>,
        id: &str,
        issue: bool,
        now: Instant,
    ) -> Result<()> {
        let receipt = key(p, c)?;
        receipt.write(self, p, &id, id, now)?;
        if issue {
            receipt.event(self, "report_card.published", id)?;
            receipt.event(self, "bulletin.requested", id)?;
        }
        Ok(())
    }
}
// Recreate the ordered facts used by reportCardAcademicVersion. A JSON object
// map would reorder the source keys, changing the hash for identical reports.
pub(in crate::school) fn academic_version(r: &Report) -> Result<String> {
    use edaya_school::domain::reporting::results::Section;
    use serde::ser::SerializeSeq;
    use sha2::{Digest, Sha256};
    struct Sections<'a>(&'a [Section]);
    impl Serialize for Sections<'_> {
        fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
            let mut seq = s.serialize_seq(Some(self.0.len()))?;
            for node in self.0 {
                seq.serialize_element(&(
                    &node.subject_id,
                    &node.module_id,
                    node.coefficient,
                    &node.weighting_mode,
                    node.explicit_weight,
                    &node.grading,
                    &node.section_id,
                    &node.class_subject_id,
                    &node.section_kind,
                    node.average,
                    node.weight,
                    node.rank,
                    Sections(&node.sub_results),
                ))?
            }
            seq.end()
        }
    }
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Counts {
        present_count: u32,
        absence_count: u32,
        excused_absence_count: u32,
        late_count: u32,
    }
    struct Facts<'a>(&'a Report);
    impl Serialize for Facts<'_> {
        fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
            let row = self.0;
            let mut seq = s.serialize_seq(Some(18))?;
            let instant = |at: Instant| at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            let a = &row.attendance_summary;
            let summary = Counts {
                present_count: a.present_count,
                absence_count: a.absence_count,
                excused_absence_count: a.excused_absence_count,
                late_count: a.late_count,
            };
            let mut marks = row.source_marks.iter().collect::<Vec<_>>();
            marks.sort_by_key(|m| &m.result_id);
            let mut sheets = row.source_assessments.iter().collect::<Vec<_>>();
            sheets.sort_by_key(|m| &m.assessment_id);
            macro_rules! fields {($($f:expr),*)=>{$(seq.serialize_element(&$f)?;)*}}
            fields!(
                row.id,
                row.version,
                row.student_id,
                row.class_group_id,
                row.period_id,
                row.grade_level_id,
                row.academic_year_id,
                row.report_configuration_revision,
                instant(row.generated_at),
                row.published_at.map(instant),
                row.overall_average,
                row.rank,
                row.class_size,
                row.aggregation,
                summary,
                marks,
                sheets,
                Sections(&row.section_results)
            );
            seq.end()
        }
    }
    struct Numbers;
    impl serde_json::ser::Formatter for Numbers {
        fn write_f64<W: std::io::Write + ?Sized>(
            &mut self,
            w: &mut W,
            x: f64,
        ) -> std::io::Result<()> {
            if x == 0. {
                return w.write_all(b"0");
            }
            if (1e-6..1e21).contains(&x.abs()) {
                write!(w, "{x}")
            } else {
                let v = format!("{x:e}");
                if x.abs() >= 1e21 {
                    w.write_all(v.replace('e', "e+").as_bytes())
                } else {
                    w.write_all(v.as_bytes())
                }
            }
        }
    }
    let mut bytes = Vec::new();
    Facts(r)
        .serialize(&mut serde_json::Serializer::with_formatter(
            &mut bytes, Numbers,
        ))
        .map_err(|_| Error::Storage)?;
    Ok(format!("{:x}", Sha256::digest(&bytes)))
}
