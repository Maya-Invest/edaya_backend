use super::*;

#[derive(Clone, Copy)]
pub enum ReportChange<'a> {
    Submitted {
        period: &'a str,
        students: &'a [StudentId],
    },
    Configuration {
        grade: &'a GradeId,
        year: &'a YearId,
    },
}

/// A candidate in the supplied roster or grade and year. No marks, sections
/// or publication history are needed to decide whether to invalidate it.
#[derive(Deserialize)]
pub struct DraftCandidate {
    pub id: String,
    pub status: String,
    pub version: u32,
    pub revision_status: Option<String>,
    pub revision_version: Option<u32>,
    pub period: String,
    pub sources: Option<Vec<String>>,
    pub revision_sources: Option<Vec<String>>,
}

impl ReportChange<'_> {
    pub fn transition(self, row: &DraftCandidate) -> Result<Option<DraftUpdate>> {
        if let Self::Submitted { period, .. } = self {
            let sources = if row.status == "published" {
                &row.revision_sources
            } else {
                &row.sources
            };
            if row.period != period && !sources.iter().flatten().any(|id| id == period) {
                return Ok(None);
            }
        }
        DraftUpdate::for_report(
            &row.status,
            row.version,
            row.revision_status.as_deref().zip(row.revision_version),
        )
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum DraftUpdate {
    Draft(DraftFields),
    Revision {
        #[serde(rename = "revisedDraft")]
        revised_draft: DraftFields,
    },
}

/// Even an already stale draft advances, so an earlier review cannot publish it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftFields {
    version: u32,
    calculation_stale: bool,
    rank: Option<usize>,
}

impl DraftFields {
    fn stale(version: u32) -> Result<Self> {
        Ok(Self {
            version: version.checked_add(1).ok_or(Error::Storage)?,
            calculation_stale: true,
            rank: None,
        })
    }
}

impl DraftUpdate {
    fn for_report(
        status: &str,
        version: u32,
        revision: Option<(&str, u32)>,
    ) -> Result<Option<Self>> {
        Ok(match (status, revision) {
            ("draft", _) => Some(Self::Draft(DraftFields::stale(version)?)),
            ("published", Some(("draft", version))) => Some(Self::Revision {
                revised_draft: DraftFields::stale(version)?,
            }),
            _ => None,
        })
    }
}

impl Report {
    pub fn invalidate(&mut self) -> Result<bool> {
        let revision = self
            .revised_draft
            .as_deref()
            .map(|r| (r.status.as_str(), r.version));
        let (draft, update) = match DraftUpdate::for_report(&self.status, self.version, revision)? {
            None => return Ok(false),
            Some(DraftUpdate::Draft(update)) => (self, update),
            Some(DraftUpdate::Revision { revised_draft }) => (
                self.revised_draft.as_deref_mut().ok_or(Error::Storage)?,
                revised_draft,
            ),
        };
        draft.calculation_stale = update.calculation_stale;
        draft.rank = update.rank;
        draft.version = update.version;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_failed_invalidation_never_partially_mutates_a_report() {
        let mut report: Report = serde_json::from_value(json!({
            "id":"card","version":u32::MAX,"rank":1,"calculationStale":false,
            "studentId":"s1","gradeLevelId":"g0","classGroupId":"a","periodId":"term",
            "academicYearId":"y1","reportConfigurationRevision":1,"status":"draft",
            "sourceMarks":[],"pendingCorrectionIds":[],"sourceAssessments":[],
            "pendingAssessmentIds":[],"assessmentResultCount":0,"sectionResults":[],
            "generatedAt":"2026-09-01T08:30:00Z",
            "attendanceSummary":{"presentCount":0,"absenceCount":0,"excusedAbsenceCount":0,
                "lateCount":0,"total":0,"attendanceRate":0.0}
        }))
        .unwrap();
        let before = report.clone();
        assert_eq!(report.invalidate(), Err(Error::Storage));
        assert!(report == before);
        report = report.publish(before.generated_at);
        assert_eq!(report.invalidate(), Ok(false));
        report.revised_draft = Some(Box::new(before));
        let publication = report.clone();
        assert_eq!(report.invalidate(), Err(Error::Storage));
        assert!(report == publication);
    }
}
