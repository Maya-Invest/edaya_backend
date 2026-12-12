//! Scope student and placement data before filtering, counting or pagination.
use crate::shell::StaffCatalog;
use edaya_authorization::{Actor, StudentScope};
use edaya_domain::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Collection {
    Invitations,
    Guardians,
    Links,
    Students,
    Enrollments,
    Marks,
    Sheets,
}
#[derive(Clone, Copy)]
pub enum Comparison {
    Equal,
    NotEqual,
    Less,
    Greater,
    AtMost,
    AtLeast,
}
pub enum Condition {
    Flag(&'static str, bool),
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Not(Box<Condition>),
    Compare(&'static str, Comparison, String),
    In(&'static str, Vec<String>),
    Exists(&'static str),
}
pub struct Query {
    pub filter: Condition,
    pub order: Vec<(&'static str, bool)>,
    pub offset: u32,
    pub limit: u32,
    pub count: bool,
}
pub struct Selection {
    pub guardian: Option<ActorId>,
    pub scope: StudentScope,
    pub enrollment_scopes: Vec<(YearId, StudentScope)>,
}
pub enum Records {
    Invitations(Vec<link::Invite>),
    Guardians(Vec<family::Guardian>),
    Links(Vec<family::GuardianLink>),
    Students(Vec<Student>),
    Enrollments(Vec<Enrollment>),
    Marks(Vec<attendance::Record>),
    Sheets(Vec<attendance::Sheet>),
    Count(u64),
}

pub trait Reader: StaffCatalog {
    fn records(&self, collection: Collection, scope: Selection, query: Query) -> Result<Records>;
}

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
        crate::link::authorize(actor, "ACCESS_CONTROL_MANAGE")?;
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
                crate::register::MARK_READ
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
pub type YearScopes = Vec<(YearId, StudentScope)>;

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
