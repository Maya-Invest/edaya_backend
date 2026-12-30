use crate::domain::academics::teaching;
use crate::domain::access::authorization::Actor;
use crate::domain::{
    academics::catalog::{GradingPolicy, Period},
    assessments::{self as grades, Calculation, Stage},
    enrollment::participation::{SelectionScope, day_start},
    onboarding::curriculum::ReportModule,
    reporting::results::*,
    *,
};
use crate::ports::reporting::Results;
use crate::{
    ports::timetable::LessonScope,
    services::{assessments as exams, school_life::register},
};
use std::collections::{HashMap, HashSet};

mod occurrences;
mod sources;

pub use occurrences::{Occurrence, occurrence};
pub use sources::Sources;

pub fn history(repo: &impl Results, actor: &Actor, q: &Page) -> Result<History> {
    register::student_access(repo, actor, &q.student, q.limit)?;
    let visible = exams::accessible(repo, actor, &["GRADE_READ"])?;
    let program = repo.program(actor.year())?;
    let classes = repo.classes()?;
    let mut labels = vec![];
    for offer in &program.offerings {
        if let Some(class) = classes.iter().find(|c| c.id == offer.class_group_id)
            && actor.class_visible(class)
        {
            labels.push(offer.id.clone())
        }
    }
    repo.grades_page(
        q,
        &visible.into_iter().map(|s| s.id).collect::<Vec<_>>(),
        &labels,
    )
}
pub struct PeriodResults {
    pub class: Class,
    pub period: Period,
    pub report: Option<Report>,
    pub ready: bool,
    pub average: Option<f64>,
    pub grading: Option<Calculation>,
    pub sections: Vec<Section>,
    pub marks: Vec<Contribution>,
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
    pub fn load(
        repo: &impl Results,
        student: &StudentId,
        group: &Class,
        period: &Period,
    ) -> Result<Self> {
        let year = &group.academic_year_id;
        let school = repo.school_info()?;
        if school.id != group.school_id
            || period.school_id != school.id
            || period.academic_year_id != *year
        {
            return Err(Error::Forbidden);
        }
        let begin = day_start(period.start_date, &school.time_zone, false)?;
        let end = day_start(period.end_date, &school.time_zone, true)?;
        let placements = repo
            .history(student)?
            .into_iter()
            .filter(|e| e.academic_year_id == *year)
            .collect::<Vec<_>>();
        let mut chosen = HashSet::new();
        for e in &placements {
            for p in repo.selections(&e.id)? {
                let start = begin.max(p.enrolled_at);
                let until = end.min(p.ended_at.unwrap_or(end));
                if p.deleted_at.is_none()
                    && start < until
                    && (p.scope == SelectionScope::Annual
                        || p.periods.iter().any(|w| {
                            w.starts_at.max(w.activated_at).max(start) < until.min(w.ends_at)
                        }))
                {
                    chosen.insert(p.class_subject_id);
                }
            }
        }
        let mut program = repo.program(Some(year))?;
        program.subjects.retain(|s| {
            s.grade_level_id == group.grade_level_id
                && s.academic_year_id == *year
                && s.school_id == group.school_id
        });
        program.subjects.sort_by(|a, b| {
            a.report_order
                .cmp(&b.report_order)
                .then(a.name.cmp(&b.name))
                .then(a.id.as_str().cmp(b.id.as_str()))
        });
        program
            .offerings
            .retain(|o| program.subjects.iter().any(|s| o.subject_id == s.id));
        let class_ids = placements
            .iter()
            .map(|e| e.class_group_id.clone())
            .collect::<Vec<_>>();
        let candidates = repo
            .evaluations(&class_ids)?
            .into_iter()
            .filter(|s| {
                s.period_id == period.id
                    && program.offerings.iter().any(|o| o.id == s.class_subject_id)
            })
            .collect::<Vec<_>>();
        let results =
            repo.assessment_results(&candidates.iter().map(|s| s.id.clone()).collect::<Vec<_>>())?;
        let indexed = grades::MarksBySheet::new(&results);
        let mut rows = vec![];
        let mut marks = vec![];
        for sheet in candidates {
            let mark = indexed.mark(&sheet, student);
            if mark.is_some_and(|m| m.score.is_some()) {
                chosen.insert(sheet.class_subject_id.clone());
            }
            if sheet.marks_status == Stage::Draft {
                let when = sheet.due_at.or(sheet.starts_at).or(sheet
                    .lesson_session_id
                    .as_ref()
                    .map(|id| repo.lesson(id).map(|l| l.starts_at))
                    .transpose()?);
                if mark.is_some()
                    || when.is_some()
                        && repo
                            .participants(
                                &sheet.class_group_id,
                                when.ok_or(Error::Storage)?,
                                Some(&sheet.class_subject_id),
                            )?
                            .contains(student)
                {
                    rows.push(sheet)
                }
                continue;
            }
            if !sheet.marks_review.roster_student_ids.contains(student) {
                continue;
            }
            if let Some(mark) = mark {
                let offer = program
                    .offerings
                    .iter()
                    .find(|o| o.id == sheet.class_subject_id)
                    .ok_or(Error::Storage)?;
                let rank = indexed.rankings(&sheet).get(&mark.id).copied();
                marks.push(Contribution {
                    sheet: sheet.clone(),
                    mark: mark.clone(),
                    subject: offer.subject_id.clone(),
                    rank,
                })
            }
            rows.push(sheet)
        }
        program.offerings.retain(|o| chosen.contains(&o.id));
        let policy = repo
            .grades()?
            .into_iter()
            .find(|g| g.id == group.grade_level_id && g.school_id == group.school_id)
            .and_then(|g| g.policy(year).cloned());
        let modules = repo.modules(&group.grade_level_id, year)?;
        Ok(Self {
            rows,
            marks,
            offers: program.offerings,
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
pub fn group_at_end(repo: &impl Results, student: &StudentId, period: &Period) -> Result<Class> {
    let mut candidates = repo.history(student)?.into_iter().filter(|e| {
        e.academic_year_id == period.academic_year_id
            && e.enrolled_at <= period.end_date
            && e.ended_at().is_none_or(|end| end > period.end_date)
    });
    let Some(e) = candidates.next().filter(|_| candidates.next().is_none()) else {
        return Err(grades::conflict(
            "REPORT_CARD_ENROLLMENT_AMBIGUOUS",
            "Exactly one enrollment must be effective at the end of the report period",
        ));
    };
    repo.class(&e.class_group_id)
}
pub fn family(
    repo: &impl Results,
    actor: &Actor,
    student: &StudentId,
    id: &str,
) -> Result<PeriodResults> {
    actor.require_child(student)?;
    let period = repo
        .periods()?
        .into_iter()
        .find(|p| {
            p.id == id
                && p.school_id == actor.profile().school_id
                && actor.year().is_none_or(|y| *y == p.academic_year_id)
        })
        .ok_or(Error::Forbidden)?;
    if !repo
        .history(student)?
        .iter()
        .any(|e| e.academic_year_id == period.academic_year_id)
    {
        return Err(Error::Forbidden);
    }
    let configured = repo.reports_for(student, id)?.pop();
    let aggregation = configured.as_ref().and_then(|r| r.aggregation.clone());
    let report = configured
        .filter(Report::published)
        .map(|r| repo.visible_report(r))
        .transpose()?;
    let class = match &report {
        Some(r) => repo.class(&r.class_group_id)?,
        None => group_at_end(repo, student, &period)?,
    };
    if class.academic_year_id != period.academic_year_id {
        return Err(grades::conflict(
            "REPORT_PERIOD_SCOPE_INVALID",
            "The placement must belong to the requested year",
        ));
    }
    let sources = Sources::load(repo, student, &period, aggregation, None)?;
    let data = sources.evaluations(repo, student, &class)?;
    let ready = report.is_some()
        || data.ready()
            && sources.ready
            && sources
                .prior
                .iter()
                .all(|r| r.grading_policy_revision == data.policy.as_ref().map(|p| p.revision));
    let (sections, average, grading) = if let Some(r) = &report {
        (
            r.section_results.clone(),
            r.overall_average,
            r.grading.clone(),
        )
    } else {
        let mut sections = data.sections(&class.id, ready, &sources)?;
        if ready {
            if let Some(a) = sources.reports() {
                annual_rank(
                    repo,
                    &class,
                    student,
                    a,
                    data.policy.as_ref(),
                    &mut sections,
                )?;
            } else {
                data.live_rank(repo, &class, student, &sources.periods, &mut sections)?;
            }
        }
        let (_, average) = Section::weighted(&sections);
        let grading = average
            .zip(data.policy.as_ref())
            .map(|(v, p)| Calculation::describe(v, p))
            .transpose()?;
        (sections, average, grading)
    };
    Ok(PeriodResults {
        class,
        period,
        report,
        ready,
        sections,
        average,
        grading,
        marks: data.marks,
    })
}

pub type Chapter = (Option<String>, Option<bool>, Option<String>);
impl EvaluationSet {
    fn live_rank(
        &self,
        repo: &impl Results,
        class: &Class,
        student: &StudentId,
        periods: &[Period],
        sections: &mut [Section],
    ) -> Result<()> {
        let Some(policy) = self.policy.as_ref() else {
            return Ok(());
        };
        let sheets = repo
            .evaluations(std::slice::from_ref(&class.id))?
            .into_iter()
            .filter(|s| {
                periods.iter().any(|p| p.id == s.period_id)
                    && s.marks_status == Stage::Submitted
                    && self.offers.iter().any(|o| o.id == s.class_subject_id)
            })
            .collect::<Vec<_>>();
        let marks =
            repo.assessment_results(&sheets.iter().map(|s| s.id.clone()).collect::<Vec<_>>())?;
        // Join in mark order, even when assessment IDs and mark IDs sort differently.
        let by_sheet = sheets
            .iter()
            .map(|sheet| {
                let roster = sheet
                    .marks_review
                    .roster_student_ids
                    .iter()
                    .collect::<HashSet<_>>();
                (sheet.id.as_str(), (sheet, roster))
            })
            .collect::<HashMap<_, _>>();
        let mut by_offer = HashMap::new();
        for mark in &marks {
            #[cfg(feature = "query-cost")]
            {
                grades::profile::join();
                grades::profile::sheet();
            }
            if let Some((sheet, roster)) = by_sheet.get(mark.assessment_id.as_str())
                && roster.contains(&mark.student_id)
            {
                by_offer
                    .entry(&sheet.class_subject_id)
                    .or_insert_with(HashMap::new)
                    .entry(&mark.student_id)
                    .or_insert_with(Vec::new)
                    .push((*sheet, mark));
            }
        }
        drop(by_sheet);
        Section::visit(sections, &mut |s| {
            let Some(groups) = s.class_subject_id.as_ref().and_then(|id| by_offer.get(id)) else {
                return;
            };
            let values = groups
                .iter()
                .filter_map(|(id, pairs)| {
                    grades::average(pairs, Some(policy))
                        .map(|v| (id.to_string(), grades::round(v, Some(&policy.scale))))
                })
                .collect::<Vec<_>>();
            if values
                .iter()
                .any(|(id, v)| id == student.as_str() && Some(*v) == s.average)
            {
                (s.rank, s.participant_count) = grades::competition(values)
                    .get(student.as_str())
                    .copied()
                    .unzip()
            }
        });
        Ok(())
    }
}
fn annual_rank(
    repo: &impl Results,
    class: &Class,
    student: &StudentId,
    a: &Aggregation,
    policy: Option<&GradingPolicy>,
    sections: &mut [Section],
) -> Result<()> {
    let rows = repo.results_in_class(&class.id, &a.source_period_ids)?;
    let mut members = std::collections::HashMap::new();
    for row in rows {
        members
            .entry(row.student_id.clone())
            .or_insert_with(Vec::new)
            .push(row)
    }
    Section::visit(sections, &mut |s| {
        let Some(subject) = &s.subject_id else { return };
        let values = members
            .iter()
            .filter_map(|(id, prior)| {
                a.subject_average(prior, subject)
                    .map(|v| (id.to_string(), grades::round(v, policy.map(|p| &p.scale))))
            })
            .collect::<Vec<_>>();
        if values
            .iter()
            .any(|(id, value)| id == student.as_str() && Some(*value) == s.average)
        {
            (s.rank, s.participant_count) = grades::competition(values)
                .get(student.as_str())
                .copied()
                .unzip()
        }
    });
    Ok(())
}

pub fn subject_marks(
    repo: &impl Results,
    actor: &Actor,
    q: &SubjectQuery,
) -> Result<PeriodResults> {
    let mut data = family(repo, actor, &q.student_id, &q.period_id)?;
    let section = Section::lookup(&data.sections, &q.subject_id);
    data.marks.retain(|row| {
        section.is_some_and(|s| {
            s.subject_id.as_ref() == Some(&row.subject)
                || s.class_subject_id.as_ref() == Some(&row.sheet.class_subject_id)
        })
    });
    data.marks
        .sort_by(|a, b| b.date().cmp(&a.date()).then(a.mark.id.cmp(&b.mark.id)));
    Ok(data)
}

pub struct MarkPage<'a> {
    pub section: Option<&'a Section>,
    pub items: Vec<&'a Contribution>,
    pub focus: Option<&'a Contribution>,
    pub more: bool,
}
impl PeriodResults {
    pub fn publication(&self) -> &'static str {
        if self.report.is_some() {
            "published"
        } else {
            "provisional"
        }
    }
    pub fn mark_page(
        &self,
        q: &SubjectQuery,
        cursor: Option<(Option<Instant>, String)>,
        limit: usize,
    ) -> Result<MarkPage<'_>> {
        if !(1..=100).contains(&limit) {
            return Err(Error::Invalid("Invalid limit"));
        }
        let mut items = self
            .marks
            .iter()
            .filter(|row| {
                cursor.as_ref().is_none_or(|(date, id)| {
                    row.date() < *date || row.date() == *date && row.mark.id > *id
                })
            })
            .take(limit + 1)
            .collect::<Vec<_>>();
        let more = items.len() > limit;
        items.truncate(limit);
        let focus = q
            .focus_mark_id
            .as_ref()
            .filter(|id| !items.iter().any(|row| row.mark.id == **id))
            .and_then(|id| self.marks.iter().find(|row| row.mark.id == *id));
        Ok(MarkPage {
            section: Section::lookup(&self.sections, &q.subject_id),
            items,
            focus,
            more,
        })
    }
}
