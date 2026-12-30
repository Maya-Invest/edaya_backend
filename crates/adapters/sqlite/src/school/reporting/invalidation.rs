use crate::{Sql, Store, common::encode};
use edaya_school::{
    domain::{
        Result,
        reporting::results::{DraftCandidate, ReportChange},
    },
    ports::reporting::ReportInvalidation,
};

const BATCH: usize = 128;

impl<D: Sql> ReportInvalidation for Store<D> {
    fn invalidate_reports(&self, change: ReportChange<'_>) -> Result<()> {
        match change {
            ReportChange::Submitted { students, period } => {
                // Include either aggregation as a candidate. School chooses the live draft.
                let rows = self.query(
                    "SELECT json_extract(doc,'$.id','$.status','$.version','$.revisedDraft.status','$.revisedDraft.version',
                        '$.periodId','$.aggregation.sourcePeriodIds','$.revisedDraft.aggregation.sourcePeriodIds') AS doc
                     FROM report_cards WHERE student IN (SELECT value FROM json_each(?1))
                       AND (doc->>'$.status'='draft' OR doc->>'$.revisedDraft' IS NOT NULL)
                       AND (period=?2 OR EXISTS (SELECT 1 FROM json_each(doc,'$.aggregation.sourcePeriodIds') WHERE value=?2)
                         OR EXISTS (SELECT 1 FROM json_each(doc,'$.revisedDraft.aggregation.sourcePeriodIds') WHERE value=?2))",
                    &[&encode(&students)?, period],
                )?;
                self.apply_draft_changes(change, &rows)
            }
            ReportChange::Configuration { grade, year } => {
                // Invalidation changes neither the scope nor id of a report.
                let mut after = String::new();
                loop {
                    let rows = self.query(
                        "SELECT json_array(id,doc->>'$.status',doc->>'$.version',doc->>'$.revisedDraft.status',
                            doc->>'$.revisedDraft.version',period,NULL,NULL) AS doc
                         FROM report_cards
                         WHERE coalesce(doc->>'$.revisedDraft.gradeLevelId',doc->>'$.gradeLevelId')=?
                           AND coalesce(doc->>'$.revisedDraft.academicYearId',doc->>'$.academicYearId')=? AND id>?
                           AND (doc->>'$.status'='draft' OR doc->>'$.revisedDraft' IS NOT NULL)
                         ORDER BY id LIMIT ?",
                        &[grade.as_str(), year.as_str(), &after, &BATCH.to_string()],
                    )?;
                    self.apply_draft_changes(change, &rows)?;
                    if rows.len() < BATCH {
                        return Ok(());
                    }
                    after.clone_from(&rows[BATCH - 1].id);
                }
            }
        }
    }
}

impl<D: Sql> Store<D> {
    fn apply_draft_changes(&self, change: ReportChange<'_>, rows: &[DraftCandidate]) -> Result<()> {
        let mut patches = vec![];
        for row in rows {
            if let Some(update) = change.transition(row)? {
                patches.push((&row.id, update));
            }
        }
        // JSON merge patch removes a null rank and leaves the snapshot and history intact.
        for batch in patches.chunks(BATCH) {
            let changes = encode(&batch)?;
            self.0.execute(
                "UPDATE report_cards SET doc=json_patch(doc,changes.value->1)
                 FROM json_each(?) AS changes WHERE report_cards.id=changes.value->>0",
                &[&changes],
            )?;
            if matches!(change, ReportChange::Submitted { .. }) {
                self.0.execute(
                    "INSERT INTO dashboard_reports(id,period,student,published)
                     SELECT id,period,student,doc->>'$.status'='published' FROM report_cards
                     WHERE id IN (SELECT value->>0 FROM json_each(?))
                     ON CONFLICT(id) DO UPDATE SET published=excluded.published",
                    &[&changes],
                )?;
            }
        }
        Ok(())
    }
}
