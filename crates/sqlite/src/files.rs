use super::*;
use crate::corrections::Receipt;
use edaya_application::files::{Change, Files};
use edaya_domain::files::{Attachment, Intent, Submission};
fn receipt(p: &Profile, cmd: Change<'_>) -> Result<Receipt> {
    fn build(
        p: &Profile,
        action: &'static str,
        id: &str,
        value: &impl Serialize,
    ) -> Result<Receipt> {
        if id.trim().is_empty() {
            return Err(Error::Invalid("Invalid request ID"));
        }
        Receipt::new(p, action, id, value)
    }
    match cmd {
        Change::Clear(c) => build(p, "clearTeacherSignature", &c.request_id, c),
        Change::Submit(c) => build(p, "submitStudentPhoto", &c.request_id, c),
        Change::Withdraw(c) => build(p, "withdrawStudentPhotoSubmission", &c.request_id, c),
        Change::Publish(c) => build(p, "publishStudentPhoto", &c.request_id, c),
        Change::Review(c) => build(p, "reviewStudentPhoto", &c.request_id, c),
    }
}
impl<D: Sql> Files for Store<D> {
    fn intent(&self, id: &str) -> Result<Option<Intent>> {
        Ok(self
            .query("SELECT doc FROM attachment_uploads WHERE id=?", &[id])?
            .pop())
    }
    fn start_upload(&self, p: &Profile, upload: &Intent) -> Result<()> {
        let a = &upload.attachment;
        self.0.execute(
            "INSERT INTO attachment_uploads(id,doc) VALUES(?,?)",
            &[&a.id, &encode(upload)?],
        )?;
        self.reserve_object(
            &a.storage_key,
            upload.expires_at + chrono::Duration::hours(1),
        )?;
        Receipt::new(p, "createAttachmentUpload", &a.id, a)?.write(
            self,
            p,
            &a.id,
            &a.id,
            a.created_at,
        )
    }
    fn accept_upload(&self, p: &Profile, file: &Attachment, now: Instant) -> Result<()> {
        self.0.execute(
            "INSERT INTO attachments(id,doc) VALUES(?,?)",
            &[&file.id, &encode(file)?],
        )?;
        self.0.execute(
            "DELETE FROM object_cleanup WHERE key=?",
            &[&file.storage_key],
        )?;
        Receipt::new(p, "registerAttachment", &file.id, file)?
            .write(self, p, &file.id, &file.id, now)?;
        if file.purpose == "teacher.signature" {
            Receipt::new(p, "completeTeacherSignatureUpload", &file.id, &file.id)?.write(
                self,
                p,
                &file.owner_id,
                &file.owner_id,
                now,
            )?
        }
        Ok(())
    }
    fn detached(&self, id: &str) -> Result<bool> {
        Ok(!self
            .0
            .documents("SELECT id AS doc FROM detached_files WHERE id=?", &[id])?
            .is_empty())
    }
    fn detach(&self, id: &str, now: Instant) -> Result<()> {
        self.retire_object(id, now)?;
        self.0.execute("INSERT OR IGNORE INTO detached_files(id,purge_after) SELECT id,? FROM attachments WHERE id=?",&[&(now+chrono::Duration::days(30)).to_rfc3339(),id])
    }
    fn reserve_object(&self, key: &str, after: Instant) -> Result<()> {
        self.0.execute("INSERT INTO object_cleanup(key,after) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET after=max(after,excluded.after)",&[key,&edaya_domain::documents::iso(after)])
    }
    fn retire_object(&self, id: &str, at: Instant) -> Result<()> {
        let after = edaya_domain::documents::iso(at + chrono::Duration::days(30));
        self.0.execute("INSERT OR IGNORE INTO object_cleanup(key,after,retired) SELECT storage_key,?,id FROM attachments WHERE id=?",&[&after,id])
    }
    fn next_disposal(&self) -> Result<Option<(String, Instant)>> {
        // Frozen assets must remain usable for an outstanding render or a retry.
        Ok(self.query("SELECT json_array(c.key,c.after) AS doc FROM object_cleanup c
            WHERE (c.retired IS NOT NULL OR NOT EXISTS(SELECT 1 FROM attachments WHERE storage_key=c.key))
            AND (c.retired IS NULL OR NOT EXISTS(SELECT 1 FROM documents d,json_each(d.doc,'$.assets') a WHERE d.state IN ('requested','rendering','failed') AND a.value->>'$.storageKey'=c.key))
            ORDER BY c.after,c.key LIMIT 1",&[])?.pop())
    }
    fn disposed(&self, key: &str) -> Result<()> {
        self.0.execute("INSERT OR IGNORE INTO detached_files(id,purge_after) SELECT retired,after FROM object_cleanup WHERE key=? AND retired IS NOT NULL",&[key])?;
        self.0
            .execute("DELETE FROM object_cleanup WHERE key=?", &[key])
    }
    fn asset_school(&self, school: &School) -> Result<()> {
        self.0.execute(
            "UPDATE school SET doc=? WHERE school_id=?",
            &[&encode(school)?, school.id.as_str()],
        )
    }
    fn attachment(&self, id: &str) -> Result<Option<Attachment>> {
        Ok(self
            .query("SELECT doc FROM attachments WHERE id=? AND id NOT IN(SELECT id FROM detached_files)", &[id])?
            .pop())
    }
    fn attachments(&self, ids: &[String]) -> Result<Vec<Attachment>> {
        self.query("SELECT doc FROM attachments WHERE id NOT IN(SELECT id FROM detached_files) AND (?1='[]' OR id IN(SELECT value FROM json_each(?1))) ORDER BY id",&[&encode(&ids)?])
    }
    fn submission(&self, id: &str) -> Result<Option<Submission>> {
        Ok(self
            .query("SELECT doc FROM photo_submissions WHERE id=?", &[id])?
            .pop())
    }
    fn photos(&self, student: Option<&StudentId>) -> Result<Vec<Submission>> {
        self.query("SELECT doc FROM photo_submissions WHERE ?1='' OR student=?1 ORDER BY updated DESC,id DESC",&[student.map_or("",StudentId::as_str)])
    }
    fn save_photo(&self, row: &Submission) -> Result<()> {
        self.0.execute("INSERT INTO photo_submissions(id,doc) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&row.id,&encode(row)?])?;
        self.0.execute("INSERT INTO family_portraits(id,student,status,created) VALUES(?,?,?,?) ON CONFLICT(id) DO UPDATE SET status=excluded.status",&[&row.id,row.student_id.as_str(),&row.status,&edaya_domain::documents::iso(row.created_at)])
    }
    fn previous_change(&self, p: &Profile, cmd: Change<'_>) -> Result<Option<String>> {
        receipt(p, cmd)?.read(self)
    }
    fn finish_change(&self, p: &Profile, cmd: Change<'_>, id: &str, now: Instant) -> Result<()> {
        let r = receipt(p, cmd)?;
        r.write(self, p, &id, id, now)?;
        if matches!(cmd, Change::Review(_)) {
            r.event(self, "student_photo.reviewed", id)?
        }
        Ok(())
    }
}
