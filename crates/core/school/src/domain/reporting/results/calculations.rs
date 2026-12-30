use super::*;
use crate::domain::assessments::{self as grades, MarksBySheet, Stage};
use catalog::Period;

pub struct Sources {
    pub periods: Vec<Period>,
    pub published: Vec<Period>,
    pub prior: Vec<Report>,
    pub ready: bool,
    pub aggregation: Option<Aggregation>,
}
impl Sources {
    pub fn reports(&self) -> Option<&Aggregation> {
        self.aggregation
            .as_ref()
            .filter(|a| a.source == "report_cards")
    }
}

// Source order is part of the report. Never iterate a map to emit marks
// or choose the first offering for a student who transferred classes.
pub(crate) struct PeriodSheets {
    pub chosen: HashSet<OfferingId>,
    pub sheets: Vec<Sheet>,
}

pub(crate) struct AssessmentInputs {
    pub periods: Vec<PeriodSheets>,
    pub marks: Vec<Mark>,
}

pub struct EvaluationSet {
    pub rows: Vec<grades::Sheet>,
    pub marks: Vec<Contribution>,
    pub offers: Vec<teaching::ClassSubject>,
    pub subjects: Vec<teaching::Subject>,
    pub policy: Option<GradingPolicy>,
    pub modules: Vec<ReportModule>,
}
impl EvaluationSet {
    pub(crate) fn calculate(
        student: &StudentId,
        program: teaching::Program,
        policy: Option<GradingPolicy>,
        modules: Vec<ReportModule>,
        periods: &[PeriodSheets],
        indexed: &MarksBySheet<'_>,
    ) -> Result<Self> {
        let subjects = program
            .offerings
            .iter()
            .map(|o| (&o.id, &o.subject_id))
            .collect::<HashMap<_, _>>();
        let mut offers = vec![];
        let mut seen = HashSet::new();
        let mut rows = vec![];
        let mut marks = vec![];
        for period in periods {
            let mut chosen = period.chosen.clone();
            for sheet in &period.sheets {
                if sheet.marks_status == Stage::Draft {
                    rows.push(sheet.clone());
                    continue;
                }
                let mark = indexed.mark(sheet, student);
                if mark.is_some_and(|m| m.score.is_some()) {
                    chosen.insert(sheet.class_subject_id.clone());
                }
                if !sheet.marks_review.roster_student_ids.contains(student) {
                    continue;
                }
                if let Some(mark) = mark {
                    let subject = subjects
                        .get(&sheet.class_subject_id)
                        .ok_or(Error::Storage)?;
                    marks.push(Contribution {
                        sheet: sheet.clone(),
                        mark: mark.clone(),
                        subject: (*subject).clone(),
                        rank: indexed.rankings(sheet).get(&mark.id).copied(),
                    });
                }
                rows.push(sheet.clone());
            }
            for offer in &program.offerings {
                if chosen.contains(&offer.id) && seen.insert(&offer.id) {
                    offers.push(offer.clone());
                }
            }
        }
        Ok(Self {
            rows,
            marks,
            offers,
            subjects: program.subjects,
            policy,
            modules,
        })
    }
    pub fn ready(&self) -> bool {
        self.policy.as_ref().is_some_and(|p| {
            p.status.as_deref() == Some("completed")
                && self.marks.iter().all(|m| {
                    m.mark
                        .calculation
                        .as_ref()
                        .is_none_or(|c| c.policy_revision == p.revision)
                })
        }) && self
            .subjects
            .iter()
            .all(|s| s.workload.coefficient.is_some())
    }
    pub fn sections(
        &self,
        class: &ClassId,
        calculate: bool,
        sources: &Sources,
    ) -> Result<Vec<Section>> {
        let policy = self.policy.as_ref().filter(|_| calculate);
        let mut rows = vec![];
        for subject in &self.subjects {
            let mut offers = self.offers.iter().filter(|o| o.subject_id == subject.id);
            let Some(offering) = offers
                .clone()
                .find(|o| o.class_group_id == *class)
                .or_else(|| offers.next())
            else {
                continue;
            };
            let pairs = self
                .marks
                .iter()
                .filter(|m| {
                    m.subject == subject.id
                        && sources
                            .published
                            .iter()
                            .any(|period| period.id == m.sheet.period_id)
                })
                .map(|m| (&m.sheet, &m.mark))
                .collect::<Vec<_>>();
            let average = policy.and_then(|p| {
                if let Some(a) = sources.reports() {
                    a.subject_average(&sources.prior, &subject.id)
                } else {
                    grades::average(&pairs, Some(p))
                }
            });
            if average.is_some() && subject.workload.coefficient.is_none() {
                return Err(grades::conflict(
                    "REPORT_SUBJECT_COEFFICIENT_REQUIRED",
                    "Set coefficients for all contributing subjects",
                ));
            }
            rows.push(Section::subject(
                subject,
                offering.id.clone(),
                policy,
                average,
            )?);
        }
        Section::group(&self.modules, rows, policy)
    }
}
