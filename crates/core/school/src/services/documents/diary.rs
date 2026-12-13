use super::*;
use crate::domain::{academics::teaching::Teaching, assessments::Category};
use serde_json::json;
use std::collections::{BTreeSet, HashMap};

/// Check the offerings frozen into the PDF again on every read, including previously
/// issued documents. A teacher can lose one subject while retaining access to the class.
pub(super) fn authorize(
    repo: &impl Documents,
    actor: &Actor,
    class: Option<&Class>,
    book: &LogbookFacts,
) -> Result<()> {
    let class = class.ok_or(Error::Forbidden)?;
    let program = repo.program(Some(&class.academic_year_id))?;
    if book.offerings.is_empty()
        || !book.offerings.iter().all(|id| {
            program
                .offerings
                .iter()
                .any(|o| o.id == *id && actor.offering_access("CLASS_LOGBOOK_READ", class, o, None))
        })
    {
        return Err(Error::Forbidden);
    }
    Ok(())
}

pub(super) fn source(
    repo: &impl Documents,
    school: &School,
    q: &Issue,
    now: Instant,
) -> Result<Source> {
    let class = repo.class(&ClassId::new(&q.source_id)?)?;
    if class.school_id != school.id {
        return Err(Error::Forbidden);
    }
    let year = school_year(repo, &class.academic_year_id)?;
    let period = if let Some(id) = &q.academic_period_id {
        let p = repo
            .periods()?
            .into_iter()
            .find(|p| p.id == *id && p.school_id == school.id)
            .ok_or(Error::Forbidden)?;
        if p.academic_year_id != year.id {
            return Err(conflict(
                "ACADEMIC_PERIOD_SCOPE_MISMATCH",
                "Period belongs to a different academic year",
            ));
        }
        Some(p)
    } else {
        None
    };
    let mut program = repo.program(Some(&year.id))?;
    program.offerings.retain(|o| {
        o.class_group_id == class.id
            && q.class_subject_id
                .as_ref()
                .is_none_or(|id| o.id.as_str() == id)
    });
    if q.class_subject_id.is_some() && program.offerings.is_empty() {
        return Err(Error::Forbidden);
    }
    program.subjects.retain(|s| {
        s.school_id == school.id && program.offerings.iter().any(|o| o.subject_id == s.id)
    });
    let scope = LessonScope {
        classes: vec![],
        lessons: vec![],
        subjects: program.offerings.iter().map(|o| o.id.clone()).collect(),
    };
    let lessons = repo
        .sessions(&scope, None)?
        .into_iter()
        .filter(|l| {
            l.school_id == school.id
                && l.class_group_id == class.id
                && period
                    .as_ref()
                    .is_none_or(|p| l.starts_at >= p.start_date && l.starts_at <= p.end_date)
        })
        .collect();
    let data = crate::services::school_life::logbook::curriculum(repo, &program, lessons)?;
    let mut facts = Facts::from_school(school, &year, false);
    let locale = q.locale.as_deref().unwrap_or("fr");
    let en = locale == "en";
    let labels = repo.document_labels();
    let chapters = data
        .links
        .iter()
        .filter_map(|link| {
            let m = data
                .matters
                .iter()
                .find(|m| m.id == link.subject_matter_id)?;
            Some((&link.id, labels.chapter(&m.name, en)))
        })
        .collect::<HashMap<_, _>>();
    let mut progress = HashMap::<_, Vec<BookChapter>>::new();
    for entry in data.entries {
        let Some(name) = chapters
            .get(&entry.class_subject_matter_id)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let coverage_label = match (en, entry.completed) {
            (true, None) => "Historical reference",
            (false, None) => "Référence historique",
            (true, Some(true)) => "Completed in this session",
            (false, Some(true)) => "Chapitre terminé pendant cette séance",
            (true, Some(false)) => "Covered",
            (false, Some(false)) => "Abordé",
        }
        .into();
        progress
            .entry(entry.lesson_session_id)
            .or_default()
            .push(BookChapter {
                name: name.into(),
                coverage_label,
                notes: entry.notes.filter(|s| !s.is_empty()),
            });
    }
    let mut homework = HashMap::<_, Vec<String>>::new();
    for a in repo.evaluations(std::slice::from_ref(&class.id))? {
        if a.kind == Category::Homework
            && let Some(id) = a.lesson_session_id
        {
            let text = a.description.unwrap_or(a.title);
            if !text.trim().is_empty() {
                homework.entry(id).or_default().push(text.trim().to_owned());
            }
        }
    }
    let faculty = repo.teachers(None)?;
    let mut teachers = HashMap::<_, BTreeSet<String>>::new();
    for a in repo
        .assignments(None, Some(&year.id))?
        .into_iter()
        .filter(|a| a.effective(now))
    {
        if let Teaching::Subject { class_subject_id } = a.teaching
            && let Some(t) = faculty
                .iter()
                .find(|f| f.id == a.teacher_id && f.school_id == school.id && f.is_active)
        {
            teachers
                .entry(class_subject_id)
                .or_default()
                .insert(format!("{} {}", t.first_name, t.last_name));
        }
    }
    let mut subjects = vec![];
    let mut offerings = vec![];
    let mut session_count = 0;
    let mut by_subject = HashMap::<_, Vec<BookEntry>>::new();
    let mut sessions = data.lessons;
    sessions.sort_by_key(|l| l.starts_at);
    for l in sessions {
        let chapters = progress.remove(&l.id);
        let homework = homework.remove(&l.id).map(|texts| texts.join("\n"));
        let content = family_note(l.session_note.as_deref());
        if chapters.is_none() && homework.is_none() && content.is_none() {
            continue;
        }
        let title = chapters
            .as_ref()
            .and_then(|c| c.first())
            .map_or(l.display_label, |v| v.name.clone());
        by_subject
            .entry(l.class_subject_id)
            .or_default()
            .push(BookEntry {
                date: facts.day(l.starts_at)?,
                time_label: format!("{}–{}", facts.time(l.starts_at)?, facts.time(l.ends_at)?),
                title,
                content,
                homework,
                chapters,
                status: l.status.label().into(),
            });
        session_count += 1;
    }
    for o in program.offerings {
        let Some(entries) = by_subject.remove(&o.id) else {
            continue;
        };
        let name = program
            .subjects
            .iter()
            .find(|s| s.id == o.subject_id)
            .map_or_else(
                || o.id.to_string(),
                |s| labels.subject(&s.name, s.short_name.as_deref(), en),
            );
        let teacher_name = teachers
            .remove(&o.id)
            .map(|all| all.into_iter().collect::<Vec<_>>().join(", "));
        offerings.push(o.id);
        subjects.push(BookSubject {
            name,
            entries,
            teacher_name,
        });
    }
    if subjects.is_empty() {
        return Err(missing());
    }
    let payload = BookPayload {
        school_name: school.name.clone(),
        school_city: school.city.clone().filter(|s| !s.is_empty()),
        school_year: year.name.clone(),
        class_label: labels.class(&class.name, en),
        document_title: template(repo, &q.template_key)?.title(locale)?,
        period_label: period.as_ref().map(|p| Catalog::period(&p.name, en)),
        date_from: period
            .as_ref()
            .map(|p| facts.day(p.start_date))
            .transpose()?,
        date_to: period.as_ref().map(|p| facts.day(p.end_date)).transpose()?,
        summary: BookCounts {
            session_count,
            subject_count: subjects.len(),
        },
        subjects,
    };
    let mut input = json!({"formatVersion":2,"payload":payload});
    if let Some(p) = period {
        input["periodId"] = p.id.into();
    }
    if let Some(s) = &q.class_subject_id {
        input["classSubjectId"] = s.clone().into();
    }
    let version = repo.document_version(&input)?;
    facts.logbook = Some(Box::new(LogbookFacts { offerings, payload }));
    Ok(Source {
        facts,
        version,
        student: None,
        class: Some(class),
        year,
    })
}
