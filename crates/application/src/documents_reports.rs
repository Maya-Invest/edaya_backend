use super::*;
use edaya_domain::{
    results::{Report, Section},
    teaching::Teaching,
};
use std::collections::{BTreeMap, HashSet};

pub(super) fn report_source(
    repo: &impl Documents,
    school: &School,
    q: &Issue,
    now: Instant,
) -> Result<Source> {
    let mut report = repo.report(&q.source_id)?.ok_or_else(missing)?;
    let period = repo
        .periods()?
        .into_iter()
        .find(|p| p.id == report.period_id)
        .ok_or_else(missing)?;
    if !report.published() || !period.is_published {
        return Err(unpublished());
    }
    let year = school_year(repo, &report.academic_year_id)?;
    let class = repo.class(&report.class_group_id)?;
    let student = repo.student(&report.student_id)?;
    if period.school_id != school.id
        || class.school_id != school.id
        || period.academic_year_id != year.id
        || class.academic_year_id != year.id
        || report.grade_level_id != class.grade_level_id
    {
        return Err(Error::Forbidden);
    }
    let mut version = format!(
        "{}:{}:{}",
        iso(report.published_at.ok_or_else(unpublished)?),
        period.id,
        report.report_configuration_revision
    );
    if let Some(row) = repo.feedback(&report.id, false)? {
        version.push_str(&format!(":comments:{}", row.version));
        report.apply_feedback(&row);
    }
    let ids = Section::flat(&report.section_results)
        .into_iter()
        .filter_map(|s| s.class_subject_id.clone())
        .collect::<HashSet<_>>();
    let program = repo.program(Some(&year.id))?;
    if ids.iter().any(|id| {
        !program
            .offerings
            .iter()
            .any(|o| o.id == *id && o.class_group_id == class.id)
    }) {
        return Err(Error::Forbidden);
    }
    let mut teachers = BTreeMap::<String, Vec<Signer>>::new();
    let mut homeroom = Vec::new();
    let faculty = repo.teachers(None)?;
    for a in repo
        .assignments(None, Some(&year.id))?
        .into_iter()
        .filter(|a| a.effective(now))
    {
        let group = match a.teaching {
            Teaching::Subject { class_subject_id } if ids.contains(&class_subject_id) => {
                teachers.entry(class_subject_id.to_string()).or_default()
            }
            Teaching::Homeroom { class_group_id } if class_group_id == class.id => &mut homeroom,
            _ => continue,
        };
        if let Some(t) = faculty
            .iter()
            .find(|t| t.id == a.teacher_id && t.is_active && t.school_id == school.id)
            && !group.iter().any(|s| s.teacher_id == t.id)
        {
            group.push(Signer {
                teacher_id: t.id.clone(),
                name: format!("{} {}", t.first_name, t.last_name),
                signature_attachment_id: t.signature_attachment_id.clone(),
            })
        }
    }
    let mut peers = repo.report_rows(std::slice::from_ref(&class.id), Some(&period.id))?;
    let annual = if q.template_key == "annual-report-card.v1" {
        let data = super::annual::collect(repo, &report, &period, &program)?;
        peers.retain(|p| super::annual::comparable(&report, p));
        Some(data)
    } else {
        None
    };
    let peers = report.peers(&peers);
    let mut facts = Facts::from_school(school, &year, annual.is_some());
    facts.class_label = Some(class.name.clone());
    facts.student_name = Some(student_name(&student));
    facts.matricule = student.identifier.clone();
    facts.birth_date = student.birth_date;
    facts.report = Some(Box::new(ReportFacts {
        annual,
        result: report.snapshot(),
        period_label: period.name,
        school_email: school.email.clone(),
        place_of_birth: student.place_of_birth.clone(),
        nationality: student.nationality.clone(),
        gender: student.gender.clone(),
        teachers,
        homeroom,
        peers,
    }));
    if q.template_key == "annual-report-card.v1" {
        version=repo.document_version(&serde_json::json!({"academicVersion":repo.academic_version(&report)?,"revision":version,"locale":q.locale,"facts":facts}))?;
    }
    Ok(Source {
        version,
        student: Some(student),
        class: Some(class),
        year,
        facts,
    })
}
pub(super) fn signatures(
    repo: &impl Documents,
    school: &School,
    facts: &Facts,
    map: &mut Assets,
) -> Result<()> {
    let faculty = facts
        .report
        .iter()
        .flat_map(|v| v.teachers.values().flatten().chain(&v.homeroom));
    for t in faculty.chain(facts.incident.iter().flat_map(|i| &i.reporters)) {
        let Some(id) = &t.signature_attachment_id else {
            continue;
        };
        let key = format!("teacher:{}", t.teacher_id);
        if map.contains_key(&key) {
            continue;
        }
        let file = repo
            .attachment(id)?
            .filter(|f| {
                f.owner_id == t.teacher_id.as_str()
                    && f.school_id == school.id
                    && f.purpose == "teacher.signature"
                    && f.status == "ready"
            })
            .ok_or_else(|| {
                conflict(
                    "DOCUMENT_ASSET_MISSING",
                    "A teacher signature is unavailable",
                )
            })?;
        map.insert(key, file);
    }
    Ok(())
}

// Only called inside an authorized publication transaction. A manual issue goes
// through the normal document export checks and has its own receipt.
pub(crate) fn queue_report(
    repo: &impl Documents,
    p: &Profile,
    row: &Report,
    replacement: Option<String>,
    now: Instant,
) -> Result<()> {
    let id = replacement.clone().unwrap_or_else(|| repo.generate_id());
    let mut input = Issue {
        request_id: id.clone(),
        id: Some(id),
        template_key: "report-card.v1".into(),
        source_id: row.id.clone(),
        academic_year_id: Some(row.academic_year_id.clone()),
        academic_period_id: Some(row.period_id.clone()),
        class_subject_id: None,
        student_id: Some(row.student_id.clone()),
        class_group_id: Some(row.class_group_id.clone()),
        teacher_id: None,
        staff_fields: None,
        issuance_id: None,
        locale: Some("fr".into()),
    };
    let prior = if replacement.is_some() {
        repo.projections()?
            .into_iter()
            .rev()
            .find(|v| {
                v.template_key == input.template_key && v.source_id == row.id && v.status == "ready"
            })
            .map(|v| {
                input.locale = Some(v.locale);
                v.id
            })
    } else {
        None
    };
    let locale = input.locale.clone().unwrap_or_else(|| "fr".into());
    let packet = prepare(repo, input, locale, p, None, prior, now)?;
    repo.write_packet(&packet)
}
pub(super) fn transcript(repo: &impl Documents, school: &School, q: &Issue) -> Result<Source> {
    let r = repo.report(&q.source_id)?.ok_or_else(missing)?;
    let class = repo.class(&r.class_group_id)?;
    let student = repo.student(&r.student_id)?;
    let year = school_year(repo, &r.academic_year_id)?;
    let periods = repo
        .periods()?
        .into_iter()
        .filter(|p| p.academic_year_id == year.id && p.school_id == school.id)
        .collect::<Vec<_>>();
    let p = periods
        .iter()
        .find(|p| p.id == r.period_id)
        .ok_or(Error::Forbidden)?;
    if student.school_id != school.id
        || class.school_id != school.id
        || class.academic_year_id != year.id
    {
        return Err(Error::Forbidden);
    }
    if !r.published() || !p.is_published {
        return Err(unpublished());
    }
    let mut rows = vec![];
    let mut keys = vec![];
    for record in repo.transcript_results(&student.id, &year.id)? {
        if let Some(p) = periods.iter().find(|p| p.id == record.period_id) {
            rows.push(TranscriptLine {
                period: p.name.clone(),
                average: record.overall_average,
                grading: record.grading,
            });
            keys.push(format!(
                "{}:{}",
                record.id,
                record.published_at.map(iso).unwrap_or_default()
            ));
        }
    }
    if rows.is_empty() {
        return Err(unpublished());
    }
    keys.sort();
    let mut facts = Facts::from_school(school, &year, true);
    facts.transcript = Some(rows);
    facts.student_name = Some(student_name(&student));
    facts.class_label = Some(class.name.clone());
    Ok(Source {
        version: keys.join("|"),
        student: Some(student),
        class: Some(class),
        year,
        facts,
    })
}
