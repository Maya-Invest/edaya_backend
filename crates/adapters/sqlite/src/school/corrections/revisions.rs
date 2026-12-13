use crate::school::receipts::Receipt;
use crate::{Sql, Store, common::encode};
use edaya_school::domain::{ClassId, Error, Instant, Profile, Result};

use edaya_school::domain::{corrections::*, school_life::attendance::Record};
use edaya_school::ports::corrections::{Command, Corrections, MarkCommand};

impl Receipt {
    fn correction(p: &Profile, command: Command<'_>) -> Result<Self> {
        match command {
            Command::Submit(c) => Self::new(p, c.key(), &c.request_id, c),
            Command::Decide(a, c) => Self::new(p, a.key(), &c.request_id, c),
        }
    }
    fn mark(p: &Profile, command: MarkCommand<'_>) -> Result<Self> {
        match command {
            MarkCommand::Arrival(c) => Self::new(p, "recordAttendanceArrival", &c.request_id, c),
            MarkCommand::Departure(c) => {
                Self::new(p, "recordAttendanceDeparture", &c.request_id, c)
            }
            MarkCommand::Correct(c) => Self::new(p, "correctAttendanceMark", &c.request_id, c),
        }
    }
}

impl<D: Sql> Corrections for Store<D> {
    fn comment_record(&self, id: &str) -> Result<edaya_school::domain::reporting::results::Report> {
        self.query("SELECT doc FROM report_cards WHERE id=?", &[id])?
            .pop()
            .ok_or(Error::Forbidden)
    }
    fn feedback(
        &self,
        id: &str,
        visible_only: bool,
    ) -> Result<Option<edaya_school::domain::reporting::results::Report>> {
        Ok(self.query("SELECT doc FROM report_replacements WHERE report=? AND (?='all' OR status='ready') ORDER BY rowid DESC LIMIT 1",&[id, if visible_only {"ready"} else {"all"}])?.pop())
    }
    fn feedback_history(&self, id: &str) -> Result<Vec<FeedbackEvent>> {
        self.query("SELECT json_object('at',r.requested,'subjectId',t.doc->>'$.decidedBy','snapshot',json(r.doc),'previousSnapshot',json(t.snapshot)) AS doc FROM report_replacements r JOIN teacher_corrections t ON t.workflow='report_comments' AND t.target=r.report AND t.doc->>'$.documentIssuanceId'=r.issuance WHERE r.report=? ORDER BY r.rowid",&[id])
    }
    fn publication_pending(&self, id: &str) -> Result<bool> {
        Ok(!self.0.documents("SELECT issuance AS doc FROM report_replacements WHERE report=? AND status='requested'",&[id])?.is_empty())
    }
    fn request_replacement(
        &self,
        report: &edaya_school::domain::reporting::results::Report,
        issuance: &str,
        now: Instant,
    ) -> Result<()> {
        self.0.execute("INSERT INTO report_replacements(issuance,report,doc,requested,status) VALUES(?,?,?,?,'requested')",&[issuance,&report.id,&encode(report)?,&now.to_rfc3339()])
    }

    fn correction(&self, id: &str) -> Result<Option<(Correction, Snapshot)>> {
        Ok(self.query("SELECT json_array(json(doc),json(snapshot)) AS doc FROM teacher_corrections WHERE id=?",&[id])?.pop())
    }
    fn corrections_for(&self, workflow: &str, id: &str) -> Result<Vec<Correction>> {
        self.query(
            "SELECT doc FROM teacher_corrections WHERE workflow=? AND target=? ORDER BY created,id",
            &[workflow, id],
        )
    }
    fn review_queue(&self, workflow: &str, classes: &[ClassId]) -> Result<Vec<Correction>> {
        self.query("SELECT doc FROM teacher_corrections WHERE workflow=? AND class IN(SELECT value FROM json_each(?)) ORDER BY created,id",&[workflow,&encode(&classes)?])
    }
    fn save_correction(&self, row: &Correction, snapshot: &Snapshot) -> Result<()> {
        self.0.execute("INSERT INTO teacher_corrections(doc,snapshot) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc,snapshot=excluded.snapshot",&[&encode(row)?,&encode(snapshot)?])
    }
    fn correction_receipt(&self, p: &Profile, cmd: Command<'_>) -> Result<Option<Correction>> {
        Receipt::correction(p, cmd)?.read(self)
    }
    fn correction_commit(
        &self,
        p: &Profile,
        cmd: Command<'_>,
        row: &Correction,
        now: Instant,
    ) -> Result<()> {
        let receipt = Receipt::correction(p, cmd)?;
        receipt.write(self, p, row, &row.id, now)?;
        if row.status != "withdrawn" {
            receipt.event(self, receipt.action, &row.id)?;
        }
        if let Some(issuance) = row.document_issuance_id.as_ref() {
            receipt.event(self, "bulletin.replacement", issuance)?
        }
        if row.status == "approved" && row.workflow == "attendance" {
            receipt.event(self, "attendance.corrected", &row.target_id)?
        }
        Ok(())
    }
    fn mark(&self, id: &str) -> Result<Record> {
        self.one("SELECT doc FROM attendance_marks WHERE id=?", id)
    }
    fn mark_history(&self, id: &str) -> Result<Vec<MarkEvent>> {
        self.query("SELECT json_object('subjectId',subject,'action',action,'at',recorded_at,'payload',json(payload)) AS doc FROM mark_history WHERE mark=? ORDER BY version",&[id])
    }
    fn update_mark(&self, mark: &Record, event: &MarkEvent, version: u32) -> Result<()> {
        self.0.execute(
            "UPDATE attendance_marks SET doc=? WHERE id=?",
            &[&encode(mark)?, &mark.id],
        )?;
        self.0.execute("INSERT INTO mark_history(mark,version,action,subject,recorded_at,payload) VALUES(?,?,?,?,?,?)",&[&mark.id,&version.to_string(),&event.action,event.subject_id.as_str(),&event.at.to_rfc3339(),&encode(&event.payload)?])
    }
    fn mark_receipt(&self, p: &Profile, cmd: MarkCommand<'_>) -> Result<Option<MarkResult>> {
        Receipt::mark(p, cmd)?.read(self)
    }
    fn mark_commit(
        &self,
        p: &Profile,
        cmd: MarkCommand<'_>,
        result: &MarkResult,
        now: Instant,
    ) -> Result<()> {
        let receipt = Receipt::mark(p, cmd)?;
        let id = match cmd {
            MarkCommand::Arrival(c) | MarkCommand::Departure(c) => &c.record_id,
            MarkCommand::Correct(c) => &c.record_id,
        };
        receipt.write(self, p, result, id, now)?;
        if result.record.is_some() {
            receipt.event(self, "attendance.corrected", id)?
        }
        Ok(())
    }
}
