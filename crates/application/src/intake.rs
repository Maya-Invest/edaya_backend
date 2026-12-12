use crate::{
    files::Files,
    finance::{Finance, student_changed},
    people::require_student_in_year,
    records::{YearScopes, year_scopes},
};
use edaya_authorization::Actor;
use edaya_domain::{intake::*, *};

pub trait Intake: Finance + Files {
    fn labels(&self, kind: LabelKind, id: Option<&str>) -> Result<Vec<Label>>;
    fn save_label(&self, kind: LabelKind, v: &Label) -> Result<()>;
    fn label_in_use(&self, kind: LabelKind, v: &Label) -> Result<bool>;
    fn remove_label(&self, kind: LabelKind, id: &str) -> Result<()>;
    fn student_profiles(&self, scope: &YearScopes) -> Result<Vec<StudentAnnual>>;
    fn teacher_profiles(&self, years: &[YearId]) -> Result<Vec<TeacherAnnual>>;
    fn student_annual(&self, id: &StudentId, y: &YearId) -> Result<Option<StudentAnnual>>;
    fn teacher_annual(&self, id: &ActorId, y: &YearId) -> Result<Option<TeacherAnnual>>;
    fn profile_of_student(&self, id: &str) -> Result<Option<StudentAnnual>>;
    fn profile_of_teacher(&self, id: &str) -> Result<Option<TeacherAnnual>>;
    fn save_student_annual(&self, v: &StudentAnnual) -> Result<()>;
    fn save_teacher_annual(&self, v: &TeacherAnnual) -> Result<()>;
    fn remove_annual(&self, teacher: bool, id: &str) -> Result<()>;
    fn finance_exists(&self) -> Result<bool>;
    fn human_identifier(&self, q: &Correct) -> Result<Option<(Option<String>, bool)>>;
    fn taken(&self, group: Group, id: &str, value: &str) -> Result<bool>;
    fn previous_correction(&self, p: &Profile, q: &Correct) -> Result<Option<Corrected>>;
    fn commit_correction(
        &self,
        p: &Profile,
        q: &Correct,
        record: &Corrected,
        at: Instant,
    ) -> Result<()>;
}
fn allow(b: bool) -> Result<()> {
    if b { Ok(()) } else { Err(Error::Forbidden) }
}
fn catalog_access(a: &Actor, kind: LabelKind, write: bool) -> Result<()> {
    a.require_staff(&a.profile().school_id)?;
    let extra: &[&str] = match kind {
        LabelKind::Discipline => &[
            "ACADEMIC_PROGRAM_READ",
            "ACADEMIC_PROGRAM_MANAGE",
            "STAFF_READ",
            "ACCESS_CONTROL_READ",
            "ACCESS_CONTROL_MANAGE",
        ],
        LabelKind::Placement => &["STUDENT_READ", "STUDENT_MANAGE"],
        LabelKind::Role => &["STAFF_READ", "STAFF_MANAGE"],
    };
    allow(
        a.school_grant("ACADEMIC_CATALOG_MANAGE")
            || kind == LabelKind::Role && a.school_grant("STAFF_MANAGE")
            || !write
                && (a.school_grant("ACADEMIC_CATALOG_READ")
                    || extra.iter().any(|k| a.school_grant(k))),
    )
}
pub fn labels(repo: &impl Intake, a: &Actor, k: LabelKind) -> Result<Vec<Label>> {
    catalog_access(a, k, false)?;
    let rows = repo.labels(k, None)?;
    allow(rows.iter().all(|r| r.school_id == a.profile().school_id))?;
    Ok(rows)
}
fn find(repo: &impl Intake, a: &Actor, k: LabelKind, id: &str) -> Result<Option<Label>> {
    let old = repo.labels(k, Some(id))?.pop();
    allow(
        old.as_ref()
            .is_none_or(|r| r.school_id == a.profile().school_id),
    )?;
    Ok(old)
}
pub fn configure(
    repo: &impl Intake,
    a: &Actor,
    k: LabelKind,
    q: Configure,
    at: Instant,
) -> Result<Label> {
    catalog_access(a, k, true)?;
    let old = find(repo, a, k, q.id.trim())?;
    let v = q.apply(old, a.profile().school_id.clone(), at)?;
    repo.save_label(k, &v)?;
    Ok(v)
}
pub fn remove_label(repo: &impl Intake, a: &Actor, k: LabelKind, id: &str) -> Result<()> {
    catalog_access(a, k, true)?;
    let row = find(repo, a, k, id)?.ok_or(Error::Missing)?;
    if repo.label_in_use(k, &row)? {
        let (code, message) = match k {
            LabelKind::Discipline => (
                "DISCIPLINE_IN_USE",
                "Deactivate a discipline that is referenced by subjects or teachers",
            ),
            LabelKind::Placement => (
                "PLACEMENT_STATUS_IN_USE",
                "Deactivate a placement status that is referenced by students",
            ),
            LabelKind::Role => (
                "STAFF_ROLE_IN_USE",
                "Deactivate a staff role that is assigned to staff members",
            ),
        };
        return Err(Error::Conflict(code, message.into()));
    }
    repo.remove_label(k, id)
}
pub fn students(repo: &impl Intake, a: &Actor) -> Result<Vec<StudentAnnual>> {
    a.require_staff(&a.profile().school_id)?;
    let scope = year_scopes(
        a,
        &repo.school_years()?,
        &repo.classes()?,
        &["STUDENT_READ"],
    )?;
    allow(!scope.is_empty() || a.school_grant("STUDENT_READ"))?;
    repo.student_profiles(&scope)
}
pub fn teachers(repo: &impl Intake, a: &Actor) -> Result<Vec<TeacherAnnual>> {
    a.require_staff(&a.profile().school_id)?;
    let years: Vec<_> = repo
        .school_years()?
        .into_iter()
        .filter(|y| {
            y.school_id == a.profile().school_id
                && a.year().is_none_or(|sel| *sel == y.id)
                && ["STAFF_READ", "ACCESS_CONTROL_READ"]
                    .iter()
                    .any(|k| a.school_for_year(k, &y.id))
        })
        .map(|y| y.id)
        .collect();
    allow(
        !years.is_empty() || a.school_grant("STAFF_READ") || a.school_grant("ACCESS_CONTROL_READ"),
    )?;
    repo.teacher_profiles(&years)
}
pub fn student(
    repo: &impl Intake,
    a: &Actor,
    q: EditStudentAnnual,
    at: Instant,
) -> Result<StudentAnnual> {
    require_student_in_year(
        repo,
        a,
        "STUDENT_MANAGE",
        &q.student_id,
        &q.academic_year_id,
    )?;
    let old = repo.student_annual(&q.student_id, &q.academic_year_id)?;
    let prior = old.as_ref().and_then(|v| v.placement_status_id.clone());
    let v = q.apply(
        old,
        a.profile().school_id.clone(),
        || repo.generate_id(),
        at,
    )?;
    a.require_staff(&v.school_id)?;
    if let Some(id) = &v.placement_status_id {
        let status = find(repo, a, LabelKind::Placement, id)?.ok_or(Error::Forbidden)?;
        if !status.is_active && prior.as_ref() != Some(id) {
            return Err(Error::Conflict(
                "PLACEMENT_STATUS_INACTIVE",
                "Select an active placement status".into(),
            ));
        }
    }
    repo.save_student_annual(&v)?;
    if prior != v.placement_status_id {
        student_changed(
            repo,
            a,
            &v.student_id,
            &v.academic_year_id,
            "placement_status_changed",
            at,
        )?
    }
    Ok(v)
}
fn check_teacher(repo: &impl Intake, a: &Actor, id: &ActorId, y: &YearId) -> Result<()> {
    a.require_staff(&a.profile().school_id)?;
    allow(
        a.year().is_none_or(|sel| sel == y)
            && a.school_for_year("ACCESS_CONTROL_MANAGE", y)
            && repo.has_year(y)?
            && repo
                .teachers(Some(id))?
                .iter()
                .any(|t| t.school_id == a.profile().school_id),
    )
}
pub fn teacher(
    repo: &impl Intake,
    a: &Actor,
    q: EditTeacherAnnual,
    at: Instant,
) -> Result<TeacherAnnual> {
    check_teacher(repo, a, &q.teacher_id, &q.academic_year_id)?;
    let old = repo.teacher_annual(&q.teacher_id, &q.academic_year_id)?;
    let prior = old
        .as_ref()
        .map(|v| v.discipline_ids.clone())
        .unwrap_or_default();
    let v = q.apply(
        old,
        a.profile().school_id.clone(),
        || repo.generate_id(),
        at,
    )?;
    a.require_staff(&v.school_id)?;
    if !v.discipline_ids.is_empty() {
        let all = repo.labels(LabelKind::Discipline, None)?;
        for id in &v.discipline_ids {
            let d = all
                .iter()
                .find(|l| &l.id == id && l.school_id == v.school_id)
                .ok_or(Error::Forbidden)?;
            if !d.is_active && !prior.contains(id) {
                return Err(Error::Conflict(
                    "DISCIPLINE_INACTIVE",
                    "Select active disciplines".into(),
                ));
            }
        }
    }
    repo.save_teacher_annual(&v)?;
    Ok(v)
}
pub fn remove(repo: &impl Intake, a: &Actor, teacher: bool, id: &str, at: Instant) -> Result<()> {
    a.require_staff(&a.profile().school_id)?;
    if teacher {
        let r = repo.profile_of_teacher(id)?.ok_or(Error::Forbidden)?;
        a.require_staff(&r.school_id)?;
        check_teacher(repo, a, &r.teacher_id, &r.academic_year_id)?;
        repo.remove_annual(true, id)
    } else {
        let r = repo.profile_of_student(id)?.ok_or(Error::Forbidden)?;
        a.require_staff(&r.school_id)?;
        require_student_in_year(
            repo,
            a,
            "STUDENT_MANAGE",
            &r.student_id,
            &r.academic_year_id,
        )?;
        repo.remove_annual(false, id)?;
        if r.placement_status_id.is_some() {
            student_changed(
                repo,
                a,
                &r.student_id,
                &r.academic_year_id,
                "placement_status_changed",
                at,
            )?
        }
        Ok(())
    }
}
pub fn correct(repo: &impl Intake, a: &Actor, q: Correct, at: Instant) -> Result<Corrected> {
    let p = a.profile();
    a.require_staff(&p.school_id)?;
    allow(a.school_grant("ACCESS_CONTROL_MANAGE"))?;
    if q.request_id.trim().is_empty()
        || q.request_id.encode_utf16().count() > 200
        || q.entity_id.trim().is_empty()
    {
        return Err(Error::Invalid("Invalid request or entity identifier"));
    }
    match q.group {
        Group::Students => {
            let id = StudentId::new(&q.entity_id)?;
            crate::files::student_access(repo, a, &id, false)?;
            crate::files::student_access(repo, a, &id, true)?
        }
        Group::Teachers => {
            allow(a.school_grant("STAFF_READ") || a.school_grant("ACCESS_CONTROL_READ"))?
        }
        Group::Guardians => {
            allow(a.school_grant("PARENT_READ") && a.school_grant("PARENT_MANAGE"))?
        }
        Group::Staff => allow(
            (q.entity_id == p.actor_id.as_str() || a.school_grant("STAFF_READ"))
                && a.school_grant("STAFF_MANAGE"),
        )?,
    }
    if let Some(old) = repo.previous_correction(p, &q)? {
        return Ok(old);
    }
    let result = q.review(repo.human_identifier(&q)?)?;
    if let Some(value) = &result.identifier
        && repo.taken(q.group, &q.entity_id, value)?
    {
        return Err(Error::Conflict(
            "IDENTIFIER_UNAVAILABLE",
            "This identifier is unavailable".into(),
        ));
    }
    repo.commit_correction(p, &q, &result, at)?;
    Ok(result)
}
pub fn update(repo: &impl Intake, a: &Actor, q: Configuration) -> Result<School> {
    a.require_staff(&q.school_id)?;
    allow(a.school_grant("SCHOOL_LIFECYCLE_MANAGE"))?;
    let locked = q.finance_currency.is_some() && repo.finance_exists()?;
    let v = q.apply(repo.school_info()?, locked)?;
    repo.asset_school(&v)?;
    Ok(v)
}
