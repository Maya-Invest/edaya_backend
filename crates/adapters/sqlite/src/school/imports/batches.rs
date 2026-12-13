use crate::{
    Sql, Store,
    common::{digest, encode},
};
use edaya_school::domain::{Error, Instant, Result, YearId, imports::*};
use edaya_school::ports::imports::Imports;
use serde_json::Value;

impl<D: Sql> Imports for Store<D> {
    fn remove_import_link(&self, guardian: &str, id: &str) -> Result<()> {
        self.0.execute(
            "DELETE FROM guardian_links WHERE guardian=? AND id=?",
            &[guardian, id],
        )
    }
    fn import_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
    fn fingerprint(&self, v: &Value) -> Result<String> {
        digest(v)
    }
    fn import_batch(&self, id: &str) -> Result<Option<Batch>> {
        Ok(self
            .query("SELECT doc FROM import_batches WHERE id=?", &[id])?
            .pop())
    }
    fn import_history(&self, before: Option<&str>, limit: u32) -> Result<Vec<Batch>> {
        self.query("SELECT doc FROM import_batches WHERE ?1='' OR (doc->>'$.createdAt',id)<(SELECT doc->>'$.createdAt',id FROM import_batches WHERE id=?1) ORDER BY doc->>'$.createdAt' DESC,id DESC LIMIT ?2",&[before.unwrap_or(""),&limit.to_string()])
    }
    fn import_running(&self) -> Result<Option<Batch>> {
        Ok(self.query("SELECT doc FROM import_batches WHERE doc->>'$.state'='running' ORDER BY rowid LIMIT 1",&[])?.pop())
    }
    fn save_batch(&self, b: &Batch) -> Result<()> {
        self.0.execute("INSERT INTO import_batches(id,doc) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&b.id,&encode(b)?])
    }
    fn import_files(&self, id: &str) -> Result<Vec<FileRevision>> {
        self.query(
            "SELECT doc FROM import_files WHERE batch=? ORDER BY doc->>'$.revision',id",
            &[id],
        )
    }
    fn insert_file(&self, file: &FileRevision) -> Result<()> {
        self.0.execute(
            "INSERT INTO import_files(id,batch,doc) VALUES(?,?,?)",
            &[&file.id, &file.batch_id, &encode(file)?],
        )
    }
    fn import_rows(&self, id: &str) -> Result<Vec<Row>> {
        self.query(
            "SELECT doc FROM import_rows WHERE batch=? ORDER BY id",
            &[id],
        )
    }
    fn save_rows(&self, rows: &[Row], at: Instant) -> Result<()> {
        let Some(first) = rows.first() else {
            return Ok(());
        };
        for row in rows {
            if row.batch_id != first.batch_id {
                return Err(Error::Storage);
            }
            self.0.execute("INSERT INTO import_rows(id,batch,doc) VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc WHERE batch=excluded.batch AND doc<>excluded.doc",&[&row.id,&row.batch_id,&encode(row)?])?;
        }
        self.0.execute(
            "UPDATE import_batches SET version=version+1,progress_at=? WHERE id=?",
            &[
                &at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                &first.batch_id,
            ],
        )
    }
    fn import_progress(&self, id: &str) -> Result<(u32, Option<String>)> {
        self.one(
            "SELECT json_array(version,progress_at) AS doc FROM import_batches WHERE id=?",
            id,
        )
    }
    fn import_identity(&self, k: ImportKind, key: &str) -> Result<Option<Identity>> {
        Ok(self.query("SELECT json_object('targetId',target,'bound',json(iif(bound=1,'true','false'))) AS doc FROM import_sources WHERE kind=? AND source=?",&[k.name(),key])?.pop())
    }
    fn save_identity(&self, r: &Row, bound: bool) -> Result<()> {
        if self
            .import_identity(r.kind, &r.source_key)?
            .is_some_and(|i| i.bound && i.target_id != r.target_id)
        {
            return Err(violation("IMPORT_IDENTITY_CONFLICT"));
        }
        self.0.execute("INSERT INTO import_sources(kind,source,target,bound) VALUES(?,?,?,?) ON CONFLICT(kind,source) DO UPDATE SET target=excluded.target,bound=max(bound,excluded.bound)",&[r.kind.name(),&r.source_key,&r.target_id,if bound{"1"}else{"0"}])
    }
    fn import_outcome(&self, r: &Row) -> Result<Option<Row>> {
        Ok(self
            .query(
                "SELECT doc FROM import_outcomes WHERE row_id=? AND digest=?",
                &[&r.id, &r.input_digest],
            )?
            .pop())
    }
    fn save_outcome(&self, r: &Row) -> Result<()> {
        self.0.execute(
            "INSERT INTO import_outcomes(row_id,digest,doc) VALUES(?,?,?)",
            &[&r.id, &r.input_digest, &encode(r)?],
        )
    }
    fn approved_preview(&self, id: &str, rev: u32) -> Result<Option<String>> {
        Ok(self
            .0
            .documents(
                "SELECT digest AS doc FROM import_approvals WHERE batch=? AND revision=?",
                &[id, &rev.to_string()],
            )?
            .pop())
    }
    fn save_approval(&self, b: &Batch) -> Result<()> {
        self.0.execute(
            "INSERT INTO import_approvals(batch,revision,digest) VALUES(?,?,?)",
            &[
                &b.id,
                &b.revision.to_string(),
                b.preview_digest.as_deref().ok_or(Error::Storage)?,
            ],
        )
    }
    fn import_records(&self, key: &str, year: &YearId) -> Result<Vec<Value>> {
        let table=match key{
 "students"=>"students","guardians"=>"guardians","teachers"=>"teachers","staffMembers"=>"staff_members","gradeLevels"=>"grade_levels",
 "guardianLinks"=>"guardian_links","academicDisciplines"=>"academic_disciplines","placementStatuses"=>"placement_statuses","subjectCategories"=>"subject_categories",
 "classSubjects"=>return self.query("SELECT doc FROM class_subjects WHERE class IN(SELECT id FROM classes WHERE year=?) ORDER BY id",&[year.as_str()]),
 "subjectMatters"=>return self.query("SELECT doc FROM subject_matters WHERE doc->>'$.subjectId' IN(SELECT id FROM subjects WHERE year=?) ORDER BY id",&[year.as_str()]),
 _=>{
 let table=match key{
 "classGroups"=>"classes","subjects"=>"subjects","teacherAssignments"=>"teacher_assignments","catalogServices"=>"fee_catalog","studentServiceEnrollments"=>"fee_enrollments","payments"=>"fee_payments","studentYearAccounts"=>"fee_accounts","studentCharges"=>"fee_charges","studentAcademicYearProfiles"=>"student_annual_profiles","teacherAcademicYearProfiles"=>"teacher_annual_profiles","enrollments"=>"enrollments",
 _=>return Err(Error::Forbidden)};
 return self.query(&format!("SELECT doc FROM {table} WHERE doc->>'$.academicYearId'=? ORDER BY id"),&[year.as_str()])
 }
 };
        self.query(&format!("SELECT doc FROM {table} ORDER BY id"), &[])
    }
}
