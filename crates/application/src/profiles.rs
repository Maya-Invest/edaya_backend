use crate::{records::*, shell};
use edaya_authorization::Actor;
use edaya_domain::{
    directory::{ClassScope, GuardianSort, Guardians, StudentDetails},
    family::{Guardian, GuardianLink},
    *,
};

pub struct MetricsScope {
    pub grades: Vec<ClassId>,
    pub attendance: Vec<ClassId>,
}
pub trait ProfileReads: Reader {
    fn guardian_page(
        &self,
        q: &Guardians,
        access: &Selection,
        students: Option<&Selection>,
    ) -> Result<(u64, Vec<Guardian>)>;
    fn metrics(
        &self,
        id: &StudentId,
        scope: Option<&ClassScope>,
        access: MetricsScope,
    ) -> Result<(f64, Option<f64>)>;
}
fn staff(repo: &impl Reader, actor: &Actor) -> Result<()> {
    actor.require_staff(&actor.profile().school_id)?;
    let user = shell::member(repo, actor, &actor.profile().actor_id)?;
    if user.account_kind != "human" || !user.is_active {
        return Err(Error::Forbidden);
    }
    Ok(())
}
fn rows(
    repo: &impl Reader,
    actor: &Actor,
    c: Collection,
    key: &'static str,
    ids: Vec<String>,
) -> Result<Records> {
    let order = if c == Collection::Links {
        vec![("id", false)]
    } else {
        vec![]
    };
    read(
        repo,
        actor,
        c,
        Query {
            filter: Condition::In(key, ids),
            order,
            offset: 0,
            limit: u32::MAX,
            count: false,
        },
    )
}
pub fn guardian(
    repo: &impl Reader,
    actor: &Actor,
    id: &ActorId,
) -> Result<(Option<Guardian>, Vec<GuardianLink>)> {
    staff(repo, actor)?;
    let Records::Guardians(mut found) = rows(
        repo,
        actor,
        Collection::Guardians,
        "id",
        vec![id.to_string()],
    )?
    else {
        return Err(Error::Storage);
    };
    if found.is_empty() {
        return Ok((None, vec![]));
    }
    let Records::Links(links) = rows(
        repo,
        actor,
        Collection::Links,
        "guardianId",
        vec![id.to_string()],
    )?
    else {
        return Err(Error::Storage);
    };
    Ok((found.pop(), links))
}
pub fn contacts(
    repo: &impl Reader,
    actor: &Actor,
    student: &StudentId,
) -> Result<(Vec<GuardianLink>, Vec<Guardian>)> {
    staff(repo, actor)?;
    let Records::Links(links) = rows(
        repo,
        actor,
        Collection::Links,
        "studentId",
        vec![student.to_string()],
    )?
    else {
        return Err(Error::Storage);
    };
    if links.is_empty() {
        return Ok((links, vec![]));
    }
    let ids = links.iter().map(|l| l.guardian_id.to_string()).collect();
    let Records::Guardians(found) = rows(repo, actor, Collection::Guardians, "id", ids)? else {
        return Err(Error::Storage);
    };
    Ok((links, found))
}

pub struct Page {
    pub total: u64,
    pub guardians: Vec<Guardian>,
    pub links: Vec<GuardianLink>,
    pub students: Vec<Student>,
    pub enrollments: Vec<Enrollment>,
}
pub fn directory(repo: &impl ProfileReads, actor: &Actor, q: Guardians) -> Result<Page> {
    staff(repo, actor)?;
    if q.q.encode_utf16().count() > 240 || q.limit.is_some_and(|n| !(1..=100).contains(&n)) {
        return Err(Error::Invalid("Invalid guardian directory query"));
    }
    let parents = selection(repo, actor, Collection::Guardians)?;
    let children = if q.sort == GuardianSort::Students {
        Some(selection(repo, actor, Collection::Students)?)
    } else {
        None
    };
    let (total, guardians) = repo.guardian_page(&q, &parents, children.as_ref())?;
    if guardians
        .iter()
        .any(|g| g.school_id != actor.profile().school_id)
    {
        return Err(Error::Forbidden);
    }
    let mut page = Page {
        total,
        guardians,
        links: vec![],
        students: vec![],
        enrollments: vec![],
    };
    if page.guardians.is_empty() {
        return Ok(page);
    }
    let ids = page.guardians.iter().map(|g| g.id.to_string()).collect();
    let Records::Links(links) = rows(repo, actor, Collection::Links, "guardianId", ids)? else {
        return Err(Error::Storage);
    };
    page.links = links;
    if page.links.is_empty() {
        return Ok(page);
    }
    let ids = page
        .links
        .iter()
        .map(|l| l.student_id.to_string())
        .collect();
    page.students = match rows(repo, actor, Collection::Students, "id", ids) {
        Ok(Records::Students(items)) => items,
        Err(Error::Forbidden) => return Ok(page),
        Err(error) => return Err(error),
        _ => return Err(Error::Storage),
    };
    if !page.students.is_empty() {
        let ids = page.students.iter().map(|s| s.id.to_string()).collect();
        page.enrollments = match rows(repo, actor, Collection::Enrollments, "studentId", ids) {
            Ok(Records::Enrollments(items)) => items,
            Err(Error::Forbidden) => vec![],
            Err(error) => return Err(error),
            _ => return Err(Error::Storage),
        };
    }
    Ok(page)
}

pub struct StudentProfile {
    pub student: Student,
    pub placement: Option<Enrollment>,
    pub guardian: Option<Guardian>,
    pub attendance: Option<f64>,
    pub average: f64,
}
pub fn student(
    repo: &impl ProfileReads,
    actor: &Actor,
    q: StudentDetails,
) -> Result<Option<StudentProfile>> {
    staff(repo, actor)?;
    let id = &q.student_id;
    let Records::Students(mut found) = rows(
        repo,
        actor,
        Collection::Students,
        "id",
        vec![id.to_string()],
    )?
    else {
        return Err(Error::Storage);
    };
    let Some(student) = found.pop() else {
        return Ok(None);
    };
    let placement = match rows(
        repo,
        actor,
        Collection::Enrollments,
        "studentId",
        vec![id.to_string()],
    ) {
        Ok(Records::Enrollments(items)) => items.into_iter().find(|e| e.active()),
        Err(Error::Forbidden) => None,
        Err(e) => return Err(e),
        _ => return Err(Error::Storage),
    };
    let guardian = match contacts(repo, actor, id) {
        Ok((links, parents)) => links
            .first()
            .and_then(|link| parents.into_iter().find(|g| g.id == link.guardian_id)),
        Err(Error::Forbidden) => None,
        Err(e) => return Err(e),
    };
    let scoped = q.class_scope.as_ref().filter(|c| {
        placement
            .as_ref()
            .is_some_and(|p| p.class_group_id == c.class_group_id)
    });
    let mut access = MetricsScope {
        grades: vec![],
        attendance: vec![],
    };
    for class in repo.classes()? {
        if actor
            .year()
            .is_some_and(|year| year != &class.academic_year_id)
        {
            continue;
        }
        let permitted = |key| {
            actor.class_access(key, &class) || {
                let scope = actor.student_scope(key, &class.academic_year_id, &[]);
                scope.all || scope.ids.contains(id)
            }
        };
        if permitted("GRADE_READ") {
            access.grades.push(class.id.clone())
        }
        if ["ATTENDANCE_READ", "ATTENDANCE_MANAGE", "ATTENDANCE_RECORD"]
            .into_iter()
            .any(permitted)
        {
            access.attendance.push(class.id)
        }
    }
    let (average, attendance) = repo.metrics(id, scoped, access)?;
    Ok(Some(StudentProfile {
        student,
        placement,
        guardian,
        attendance,
        average,
    }))
}
