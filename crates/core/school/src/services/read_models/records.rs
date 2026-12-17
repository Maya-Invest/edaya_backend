//! Scope student and placement data before filtering, counting or pagination.
use crate::domain::access::authorization::{Actor, StudentScope};
use crate::domain::onboarding::link;
use crate::domain::*;
use crate::ports::read_models::{Collection, Query, Reader, Records, Selection, YearScopes};

pub fn read(
    repo: &impl Reader,
    actor: &Actor,
    collection: Collection,
    query: Query,
) -> Result<Records> {
    let selection = selection(repo, actor, collection)?;
    let records = repo.records(collection, selection, query)?;
    if let Records::Invitations(rows) = records {
        if rows
            .iter()
            .any(|r| r.school_id != actor.profile().school_id)
        {
            return Err(Error::Forbidden);
        }
        return Ok(Records::Invitations(
            rows.into_iter().map(link::Invite::public).collect(),
        ));
    }
    if let Records::Students(items) = &records
        && items
            .iter()
            .any(|s| s.school_id != actor.profile().school_id)
    {
        return Err(Error::Forbidden);
    }
    if let Records::Guardians(items) = &records
        && items
            .iter()
            .any(|s| s.school_id != actor.profile().school_id)
    {
        return Err(Error::Forbidden);
    }
    if let Records::Links(items) = &records
        && items
            .iter()
            .any(|s| s.school_id != actor.profile().school_id)
    {
        return Err(Error::Forbidden);
    }
    Ok(records)
}

pub(crate) fn selection(
    repo: &impl Reader,
    actor: &Actor,
    collection: Collection,
) -> Result<Selection> {
    if !matches!(
        actor.profile().kind,
        Kind::Staff | Kind::Teacher | Kind::Guardian
    ) {
        return Err(Error::Forbidden);
    }
    if collection == Collection::Invitations {
        crate::services::onboarding::link::authorize(actor, "ACCESS_CONTROL_MANAGE")?;
        return Ok(Selection {
            guardian: None,
            scope: StudentScope {
                all: true,
                ids: vec![],
                classes: vec![],
            },
            enrollment_scopes: vec![],
        });
    }
    let years = repo.school_years()?;
    let year = actor
        .year()
        .or_else(|| {
            years
                .iter()
                .find(|y| y.status == "published")
                .map(|y| &y.id)
        })
        .or_else(|| years.first().map(|y| &y.id))
        .ok_or(Error::Forbidden)?;
    let classes = repo.classes()?;
    let family = matches!(collection, Collection::Guardians | Collection::Links);
    let guardian = (family && actor.profile().kind == Kind::Guardian)
        .then(|| actor.profile().actor_id.clone());
    let permission = if family {
        if guardian.is_some() {
            "GUARDIAN_SELF_READ"
        } else {
            "PARENT_READ"
        }
    } else {
        "STUDENT_READ"
    };
    let scope = actor.student_scope(permission, year, &classes);
    let mut enrollment_scopes = vec![];
    let visible =
        |scope: &StudentScope| scope.all || !scope.ids.is_empty() || !scope.classes.is_empty();
    if matches!(
        collection,
        Collection::Enrollments | Collection::Marks | Collection::Sheets
    ) {
        let keys = match collection {
            Collection::Marks => {
                actor.require_staff(&actor.profile().school_id)?;
                crate::services::school_life::register::MARK_READ
            }
            Collection::Sheets => {
                actor.require_staff(&actor.profile().school_id)?;
                &["ATTENDANCE_READ", "ATTENDANCE_RECORD"]
            }
            _ => ENROLLMENT_ACCESS,
        };
        enrollment_scopes = year_scopes(actor, &years, &classes, keys)?;
        if enrollment_scopes.is_empty() {
            return Err(Error::Forbidden);
        }
    } else if !visible(&scope) {
        return Err(Error::Forbidden);
    }
    Ok(Selection {
        guardian,
        scope,
        enrollment_scopes,
    })
}

pub(crate) const ENROLLMENT_ACCESS: &[&str] = &[
    "STUDENT_READ",
    "ENROLLMENT_READ",
    "GRADE_MANAGE",
    "ATTENDANCE_RECORD",
    "CLASS_LOGBOOK_MANAGE",
    "DISCIPLINE_CREATE",
];

// A missing year header requests history. Preserve each year's grants
// independently, including grants that apply to a single student.
pub(crate) fn year_scopes(
    actor: &Actor,
    years: &[AcademicYear],
    classes: &[Class],
    permissions: &[&str],
) -> Result<YearScopes> {
    let mut scopes = vec![];
    for year in years
        .iter()
        .filter(|y| actor.year().is_none_or(|id| &y.id == id))
    {
        if year.school_id != actor.profile().school_id {
            return Err(Error::Forbidden);
        }
        let mut permitted = StudentScope::default();
        for key in permissions {
            let extra = actor.student_scope(key, &year.id, classes);
            permitted.all |= extra.all;
            permitted.ids.extend(extra.ids);
            permitted.classes.extend(extra.classes);
            if permitted.all {
                break;
            }
        }
        if permitted.all || !permitted.ids.is_empty() || !permitted.classes.is_empty() {
            scopes.push((year.id.clone(), permitted));
        }
    }
    Ok(scopes)
}

pub enum AttendanceView {
    Staff,
    Teacher,
    Family,
}
pub fn attendance_view(actor: &Actor) -> AttendanceView {
    match actor.profile().kind {
        Kind::Staff => AttendanceView::Staff,
        Kind::Teacher => AttendanceView::Teacher,
        _ => AttendanceView::Family,
    }
}
