use crate::{Sql, Store, common::digest, common::encode};
use edaya_school::domain::{Error, Instant, Profile, Result, StudentId, YearId};

use super::history;
use crate::school::receipts::Receipt;
use edaya_school::domain::documents::{files::Attachment, *};
use edaya_school::ports::documents::{Action, Documents};

fn receipt(p: &Profile, cmd: Action<'_>) -> Result<Receipt> {
    match cmd {
        Action::Request(q) => Receipt::new(p, "requestDocumentIssuance", &q.request_id, q),
        Action::Correct(q) => Receipt::new(p, "correctDocumentIssuance", &q.request_id, q),
        Action::Void(q) => Receipt::new(p, "voidDocumentIssuance", &q.request_id, q),
        Action::Retry(q) => Receipt::new(p, "retryDocumentIssuance", &q.request_id, q),
    }
}

impl<D: Sql> Documents for Store<D> {
    fn feedback_status(&self, id: &str, state: &str) -> Result<bool> {
        let pending = self.0.documents(
            "SELECT issuance AS doc FROM report_replacements WHERE issuance=? AND status!='ready'",
            &[id],
        )?;
        if pending.is_empty() {
            return Ok(false);
        }
        self.0.execute(
            "UPDATE report_replacements SET status=? WHERE issuance=?",
            &[state, id],
        )?;
        if state == "ready" {
            self.0.execute(
                "INSERT OR IGNORE INTO command_outbox(scope,event,resource)
             SELECT scope,'report_card.revised',resource FROM command_outbox
                 WHERE event='bulletin.replacement' AND resource=?",
                &[id],
            )?;
        }
        Ok(true)
    }
    fn document_labels(&self) -> &'static Catalog {
        static LABELS: std::sync::OnceLock<Catalog> = std::sync::OnceLock::new();
        LABELS.get_or_init(|| {
            serde_json::from_str(include_str!(
                "../../../../../../data/catalogs/document-labels.json"
            ))
            .expect("pinned bilingual catalog")
        })
    }
    fn document_version(&self, value: &serde_json::Value) -> Result<String> {
        digest(value)
    }
    fn transcript_results(
        &self,
        student: &StudentId,
        year: &YearId,
    ) -> Result<Vec<edaya_school::domain::reporting::results::Report>> {
        self.query(
            "SELECT doc FROM report_cards WHERE student=? AND doc->>'$.academicYearId'=?
             AND doc->>'$.status'='published' ORDER BY id",
            &[student.as_str(), year.as_str()],
        )
    }
    fn templates(&self) -> Result<&'static [Template]> {
        static CATALOG: std::sync::OnceLock<Vec<Template>> = std::sync::OnceLock::new();
        Ok(CATALOG.get_or_init(|| {
            serde_json::from_str(include_str!(
                "../../../../../../data/catalogs/document-templates.json"
            ))
            .expect("pinned templates")
        }))
    }
    fn packet(&self, id: &str) -> Result<Option<Packet>> {
        Ok(self
            .query("SELECT doc FROM documents WHERE id=?", &[id])?
            .pop())
    }
    fn projections(&self, query: &Query) -> Result<Vec<Projection>> {
        history::list(self, query)
    }
    fn projection(&self, id: &str) -> Result<Option<Projection>> {
        Ok(self
            .query(
                "SELECT doc->'$.projection' AS doc FROM documents WHERE id=?",
                &[id],
            )?
            .pop())
    }
    fn projections_by_id(&self, ids: &[String]) -> Result<Vec<Projection>> {
        self.query(
            "SELECT doc->'$.projection' AS doc FROM documents
            WHERE id IN (SELECT value FROM json_each(?))",
            &[&encode(&ids)?],
        )
    }
    fn latest_ready(&self, template: &str, source: &str) -> Result<Option<Projection>> {
        Ok(self
            .query(
                "SELECT doc->'$.projection' AS doc FROM documents
             WHERE doc->>'$.projection.sourceId'=?1 AND doc->>'$.projection.templateKey'=?2
               AND state='ready' ORDER BY rowid DESC LIMIT 1",
                &[source, template],
            )?
            .pop())
    }
    fn family_papers(
        &self,
        student: &StudentId,
        year: &YearId,
        after: &str,
        limit: usize,
    ) -> Result<Vec<Projection>> {
        self.query(
            include_str!("sql/family_papers.sql"),
            &[student.as_str(), year.as_str(), after, &limit.to_string()],
        )
    }
    fn next_number(&self, kind: &str, year: &YearId) -> Result<u64> {
        self.0.execute("INSERT INTO document_numbers(kind,year,n) VALUES(?,?,1) ON CONFLICT(kind,year) DO UPDATE SET n=n+1",&[kind,year.as_str()])?;
        self.query(
            "SELECT CAST(n AS TEXT) AS doc FROM document_numbers WHERE kind=? AND year=?",
            &[kind, year.as_str()],
        )?
        .pop()
        .ok_or(Error::Storage)
    }
    fn write_packet(&self, row: &Packet) -> Result<()> {
        self.0.execute("INSERT INTO documents(id,doc) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&row.projection.id,&encode(row)?])?;
        let v = &row.projection;
        if v.paper()
            && let Some(student) = &v.student_id
        {
            self.0.execute(
                "INSERT OR REPLACE INTO family_papers(id,student,year) VALUES(?,?,?)",
                &[&v.id, student.as_str(), v.academic_year_id.as_str()],
            )?;
        } else {
            self.0
                .execute("DELETE FROM family_papers WHERE id=?", &[&v.id])?;
        }
        self.track_failure(
            edaya_school::domain::read_models::projections::Source::Document(
                row.projection.id.clone(),
            ),
            row.projection
                .failure_code
                .as_deref()
                .filter(|_| row.projection.status == "failed"),
            row.attempt,
        )
    }
    fn prior_issuance(&self, p: &Profile, c: Action<'_>) -> Result<Option<String>> {
        receipt(p, c)?.read(self)
    }
    fn journal(&self, p: &Profile, c: Action<'_>, id: &str, now: Instant) -> Result<()> {
        let r = receipt(p, c)?;
        r.write(self, p, &id, id, now)?;
        if !matches!(c, Action::Void(_)) {
            r.event(self, "document.render", id)?
        }
        Ok(())
    }
    fn next_job(&self, now: Instant) -> Result<Option<Packet>> {
        Ok(self
            .query(include_str!("sql/next_job.sql"), &[&now.to_rfc3339()])?
            .pop())
    }
    fn bind_document(&self, file: &Attachment) -> Result<()> {
        self.0.execute(
            "INSERT INTO attachments(id,doc) VALUES(?,?)",
            &[&file.id, &encode(file)?],
        )?;
        self.0.execute(
            "DELETE FROM object_cleanup WHERE key=?",
            &[&file.storage_key],
        )
    }
    fn has_render_lease(&self) -> Result<bool> {
        // SQLite sorts NULL first, so an unreadable deadline precedes every live lease.
        let leases = self.0.documents(
            "SELECT CASE WHEN julianday(lease) IS NULL THEN 'invalid' ELSE 'valid' END AS doc
             FROM documents WHERE state='rendering' ORDER BY julianday(lease) LIMIT 1",
            &[],
        )?;
        match leases.first().map(String::as_str) {
            None => Ok(false),
            Some("valid") => Ok(true),
            Some(_) => Err(Error::Storage),
        }
    }
}
