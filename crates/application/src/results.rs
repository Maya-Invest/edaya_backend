use crate::{
    assessments::{self as exams, Assessments},
    calendar::LessonScope,
    register::{self, Register},
};
use edaya_authorization::Actor;
use edaya_domain::{
    assessments::{self as grades, Calculation, Stage},
    catalog::{GradingPolicy, Period},
    onboarding::curriculum::ReportModule,
    participation::{SelectionScope, day_start},
    results::*,
    *,
};
use std::collections::HashSet;
pub trait Results: Assessments + Register {
    fn academic_version(&self, row: &Report) -> Result<String>;
    fn results_in_class(&self, id: &ClassId, periods: &[String]) -> Result<Vec<Report>>;
    fn modules(&self, grade: &GradeId, year: &YearId) -> Result<Vec<ReportModule>>;
    fn reports_for(&self, student: &StudentId, period: &str) -> Result<Vec<Report>>;
    fn grades_page(&self, q: &Page, ids: &[String], labels: &[OfferingId]) -> Result<History>;
}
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
        let mut rows = vec![];
        let mut marks = vec![];
        for sheet in candidates {
            let mark = results
                .iter()
                .find(|m| m.assessment_id == sheet.id && m.student_id == *student);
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
                let rank = grades::rankings(&sheet, &results).get(&mark.id).copied();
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
pub struct Occurrence {
    pub event: home::Event,
    pub record: Option<attendance::Record>,
    pub chapters: Vec<Chapter>,
    pub note: Option<String>,
    pub assessment: Option<grades::Sheet>,
    pub result: Option<exams::FamilyMark>,
}
fn lesson(repo: &impl Results, id: &LessonId) -> Result<Option<calendar::LessonSession>> {
    Ok(repo
        .sessions(
            &LessonScope {
                lessons: vec![id.clone()],
                classes: vec![],
                subjects: vec![],
            },
            None,
        )?
        .pop())
}
pub fn occurrence(
    repo: &impl Results,
    actor: &Actor,
    q: OccurrenceQuery,
    now: Instant,
) -> Result<Option<Occurrence>> {
    actor.require_child(&q.student_id)?;
    if actor.year().is_some_and(|y| y != &q.academic_year_id) {
        return Err(Error::Forbidden);
    }
    if q.kind
        .as_ref()
        .is_some_and(|k| !matches!(k.as_str(), "lesson" | "assessment"))
    {
        return Err(Error::Invalid("Invalid occurrence kind"));
    }
    let year = repo
        .school_years()?
        .into_iter()
        .find(|y| y.school_id == actor.profile().school_id && y.id == q.academic_year_id)
        .ok_or(Error::Forbidden)?;
    let lesson_id = LessonId::new(&q.occurrence_id)?;
    let session = lesson(repo, &lesson_id)?;
    let exam = repo
        .assessment(&q.occurrence_id)?
        .filter(|s| s.kind != grades::Category::Homework);
    let choose_exam =
        exam.is_some() && (session.is_none() || q.kind.as_deref() == Some("assessment"));
    let mut note = None;
    let mut assessment = None;
    let event = if let Some(s) = exam.filter(|_| choose_exam) {
        let (start, end, linked) = if let Some((start, end)) = s.starts_at.zip(s.ends_at) {
            (start, end, None)
        } else {
            let Some(id) = &s.lesson_session_id else {
                return Ok(None);
            };
            let Some(l) = lesson(repo, id)?.filter(|r| r.class_group_id == s.class_group_id) else {
                return Ok(None);
            };
            (l.starts_at, l.ends_at, Some(l.id))
        };
        let event = home::Event {
            id: s.id.clone(),
            class_group_id: s.class_group_id.clone(),
            class_subject_id: Some(s.class_subject_id.clone()),
            title: s.title.clone(),
            kind: "assessment".into(),
            starts_at: start,
            ends_at: end,
            lesson_session_id: linked,
            assessment_id: Some(s.id.clone()),
            subject_label: None,
            teacher_name: None,
            timetable_teacher_ids: vec![],
            status: None,
        };
        assessment = Some(s);
        event
    } else if let Some(l) = session {
        note = l.session_note.clone();
        l.event()
    } else {
        return Ok(None);
    };
    let zone = repo.school_info()?.time_zone;
    let history = event.ends_at <= now;
    if event.starts_at < day_start(year.start_date, &zone, false)?
        || event.starts_at >= day_start(year.end_date, &zone, true)?
        || history && event.status.as_deref() == Some("cancelled")
    {
        return Ok(None);
    }
    let prior = event
        .starts_at
        .checked_sub_signed(chrono::Duration::days(1))
        .ok_or(Error::Storage)?;
    let next = event
        .starts_at
        .checked_add_signed(chrono::Duration::days(1))
        .ok_or(Error::Storage)?;
    let start = day_start(prior, &zone, false)?;
    let end = day_start(next, &zone, true)?;
    if !repo.history(&q.student_id)?.iter().any(|e| {
        e.class_group_id == event.class_group_id
            && e.academic_year_id == year.id
            && e.enrolled_at < end
            && e.ended_at().is_none_or(|at| at > start)
    }) {
        return Ok(None);
    }
    let offer = event.class_subject_id.as_ref().ok_or(Error::Storage)?;
    let selected = repo
        .participants(&event.class_group_id, event.starts_at, Some(offer))?
        .contains(&q.student_id);
    let mut record = None;
    let mut evidence = false;
    if let Some(id) = &event.lesson_session_id
        && event.kind == "lesson"
    {
        let key = attendance::Occurrence::Lesson {
            lesson_session_id: id.clone(),
        }
        .key()?;
        if let Some(sheet) = repo.sheet(&key)? {
            record = crate::attendance::Attendance::records(repo, &key)?
                .into_iter()
                .find(|r| r.entry.student_id == q.student_id);
            evidence = record.is_some() || sheet.roster_student_ids.contains(&q.student_id)
        }
    }
    if !selected && event.starts_at < now && !evidence {
        evidence = repo
            .evaluations(std::slice::from_ref(&event.class_group_id))?
            .iter()
            .any(|s| {
                s.marks_status == Stage::Submitted
                    && s.marks_review.roster_student_ids.contains(&q.student_id)
                    && if choose_exam {
                        s.id == event.id
                    } else {
                        s.lesson_session_id.as_ref() == Some(&lesson_id)
                    }
            })
    }
    if !(selected && (history || event.starts_at >= now) || evidence && event.starts_at < now) {
        return Ok(None);
    }
    let mut chapters = vec![];
    if event.kind == "lesson" {
        for row in repo.progress(std::slice::from_ref(&lesson_id))? {
            let name = if let Some(link) = repo
                .chapter_link(&row.class_subject_matter_id)?
                .filter(|l| l.class_subject_id == *offer)
            {
                repo.chapter(&link.subject_matter_id)?.map(|c| c.name)
            } else {
                None
            };
            chapters.push((name, row.completed, row.notes))
        }
    }
    let result = if assessment
        .as_ref()
        .is_some_and(|s| s.marks_status == Stage::Submitted)
    {
        exams::child_result(repo, actor, &q.student_id, &event.id)?
    } else {
        None
    };
    Ok(Some(Occurrence {
        event,
        record,
        note,
        chapters,
        assessment,
        result,
    }))
}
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
        Section::visit(sections, &mut |s| {
            let Some(id) = s.class_subject_id.as_ref() else {
                return;
            };
            let mut groups = std::collections::HashMap::new();
            for mark in &marks {
                if let Some(sheet) = sheets.iter().find(|r| {
                    r.id == mark.assessment_id
                        && r.class_subject_id == *id
                        && r.marks_review.roster_student_ids.contains(&mark.student_id)
                }) {
                    groups
                        .entry(mark.student_id.to_string())
                        .or_insert_with(Vec::new)
                        .push((sheet, mark))
                }
            }
            let values = groups
                .into_iter()
                .filter_map(|(id, pairs)| {
                    grades::average(&pairs, Some(policy))
                        .map(|v| (id, grades::round(v, Some(&policy.scale))))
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
pub struct Sources {
    pub periods: Vec<Period>,
    pub published: Vec<Period>,
    pub prior: Vec<Report>,
    pub ready: bool,
    pub aggregation: Option<Aggregation>,
}
impl Sources {
    pub fn load(
        repo: &impl Results,
        student: &StudentId,
        target: &Period,
        aggregation: Option<Aggregation>,
        revision: Option<u32>,
    ) -> Result<Self> {
        let Some(input) = aggregation else {
            return Ok(Self {
                periods: vec![target.clone()],
                published: vec![target.clone()],
                prior: vec![],
                ready: true,
                aggregation: None,
            });
        };
        if input.source_period_ids.is_empty()
            || !matches!(input.source.as_str(), "report_cards" | "assessments")
            || input
                .period_weights_by_period_id
                .as_ref()
                .is_some_and(|w| w.values().any(|v| *v <= 0.))
        {
            return Err(Error::Invalid("Invalid aggregation source or weighting"));
        }
        let all = repo.periods()?;
        let mut seen = HashSet::new();
        let mut periods = vec![];
        let mut prior = vec![];
        let mut published = vec![];
        let mut ready = true;
        for id in &input.source_period_ids {
            if !seen.insert(id) || *id == target.id {
                return Err(grades::conflict(
                    "AGGREGATED_REPORT_CARD_PERIODS_INVALID",
                    "Contributing periods must be distinct and exclude the target",
                ));
            }
            let p = all
                .iter()
                .find(|p| {
                    p.id == *id
                        && p.academic_year_id == target.academic_year_id
                        && p.school_id == target.school_id
                })
                .ok_or_else(|| {
                    grades::conflict(
                        "AGGREGATED_REPORT_CARD_PERIODS_INVALID",
                        "Contributing periods must belong to the same school and academic year",
                    )
                })?;
            periods.push(p.clone());
            if p.is_published {
                published.push(p.clone())
            } else {
                ready = false
            }
            if input.source == "report_cards" {
                let Some(row) = repo
                    .reports_for(student, id)?
                    .pop()
                    .filter(Report::published)
                else {
                    ready = false;
                    continue;
                };
                ready &= row.revised_draft.is_none()
                    && !row.calculation_stale
                    && row.pending_assessment_ids.is_empty()
                    && row.pending_correction_ids.is_empty();
                if revision.is_some()
                    && row
                        .revised_draft
                        .as_ref()
                        .is_some_and(|r| r.grading_policy_revision == revision)
                {
                    prior.push(row.current().snapshot())
                } else {
                    prior.push(row)
                }
            }
        }
        Ok(Self {
            periods,
            published,
            prior,
            ready,
            aggregation: Some(input),
        })
    }
    pub fn reports(&self) -> Option<&Aggregation> {
        self.aggregation
            .as_ref()
            .filter(|a| a.source == "report_cards")
    }
    pub fn capture(&self, repo: &impl Results) -> Result<Option<Aggregation>> {
        let mut config = self.aggregation.clone();
        if let Some(a) = &mut config {
            a.source_report_versions = if a.source == "report_cards" {
                Some(
                    self.prior
                        .iter()
                        .map(|r| {
                            Ok(SourceReport {
                                period_id: r.period_id.clone(),
                                result_id: r.id.clone(),
                                version: r.version,
                                source_version: repo.academic_version(r)?,
                            })
                        })
                        .collect::<Result<Vec<_>>>()?,
                )
            } else {
                None
            }
        }
        Ok(config)
    }
    pub fn evaluations(
        &self,
        repo: &impl Results,
        student: &StudentId,
        class: &Class,
    ) -> Result<EvaluationSet> {
        let mut periods = self.periods.iter();
        let mut data =
            EvaluationSet::load(repo, student, class, periods.next().ok_or(Error::Storage)?)?;
        for p in periods {
            let other = EvaluationSet::load(repo, student, class, p)?;
            data.rows.extend(other.rows);
            data.marks.extend(other.marks);
            for o in other.offers {
                if !data.offers.iter().any(|r| r.id == o.id) {
                    data.offers.push(o)
                }
            }
        }
        Ok(data)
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
