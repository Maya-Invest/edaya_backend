#![forbid(unsafe_code)]
use edaya_domain::*;

mod access;
pub mod conversation;
pub mod imports;
pub struct Actor {
    profile: Profile,
    year: Option<YearId>,
    teaching: Vec<teaching::AssignedSubject>,
}
impl Actor {
    /// Bind a verified principal to a single live school profile. Headers only select it.
    pub fn select(
        principal: &Principal,
        school: &SchoolId,
        mut profile: Profile,
        year: Option<YearId>,
        now: Instant,
    ) -> Result<Self> {
        if profile.school_id != *school || profile.subject_id != principal.subject {
            return Err(Error::Forbidden);
        }
        if let Some(scope) = &principal.teacher_scope
            && (profile.kind != Kind::Teacher
                || scope.teacher_id != profile.actor_id
                || scope.school_id != *school)
        {
            return Err(Error::Forbidden);
        }
        profile.grants.retain(|g| {
            !g.scopes.is_empty()
                && g.starts_at.is_none_or(|v| v <= now)
                && g.ends_at.is_none_or(|v| v > now)
                && g.academic_year_id
                    .as_ref()
                    .zip(year.as_ref())
                    .is_none_or(|(g, y)| g == y)
        });
        if profile.kind == Kind::Teacher {
            // A session cannot inherit authority from cached teacher grants.
            profile.grants.clear();
        }
        Ok(Self {
            profile,
            year,
            teaching: vec![],
        })
    }
    pub fn profile(&self) -> &Profile {
        &self.profile
    }
    pub fn year(&self) -> Option<&YearId> {
        self.year.as_ref()
    }

    fn scopes<'a>(
        &'a self,
        permission: &'a str,
        year: &'a YearId,
    ) -> impl Iterator<Item = &'a Scope> {
        self.profile
            .grants
            .iter()
            .filter(move |g| {
                g.permission == permission && g.academic_year_id.as_ref().is_none_or(|s| s == year)
            })
            .flat_map(|g| &g.scopes)
    }
    pub fn class_access(&self, permission: &str, class: &Class) -> bool {
        class.school_id == self.profile.school_id
            && self
                .scopes(permission, &class.academic_year_id)
                .any(|s| match s {
                    Scope::School => true,
                    Scope::GradeLevel { grade_level_id } => *grade_level_id == class.grade_level_id,
                    Scope::ClassGroup { class_group_id } => *class_group_id == class.id,
                    Scope::Subject {
                        grade_level_id,
                        class_group_id: Some(id),
                        ..
                    } if self.profile.kind == Kind::Teacher => {
                        *id == class.id && *grade_level_id == class.grade_level_id
                    }
                    Scope::All { grain } => matches!(grain.as_str(), "grade_level" | "class_group"),
                    _ => false,
                })
    }
    pub fn manage(
        &self,
        student: &Student,
        placement: Option<&Class>,
        destination: &Class,
    ) -> Result<()> {
        const MANAGE: &str = "ENROLLMENT_MANAGE";
        let student_access = self
            .scopes(MANAGE, &destination.academic_year_id)
            .any(|s| match s {
                Scope::School => true,
                Scope::All { grain } => grain == "student",
                Scope::Student { student_id } => *student_id == student.id,
                _ => false,
            })
            || placement.is_some_and(|old| self.class_access(MANAGE, old));
        if self.profile.kind != Kind::Staff
            || student.school_id != self.profile.school_id
            || !student_access
            || !self.class_access(MANAGE, destination)
            || placement.is_some_and(|old| !self.class_access(MANAGE, old))
        {
            return Err(Error::Forbidden);
        }
        Ok(())
    }

    pub fn roster(&self, class: &Class, teacher_year: Option<&YearId>) -> Result<()> {
        if self
            .year()
            .is_some_and(|year| *year != class.academic_year_id)
        {
            return Err(Error::Forbidden);
        }
        match (self.profile.kind, teacher_year) {
            (Kind::Staff, None)
                if self.class_access("ENROLLMENT_READ", class)
                    && self.class_access("STUDENT_READ", class) =>
            {
                Ok(())
            }
            (Kind::Teacher, Some(y))
                if self.year() == Some(y)
                    && y == &class.academic_year_id
                    && self.class_access("CLASS_READ", class)
                    && self.class_access("ENROLLMENT_READ", class)
                    && self.class_access("STUDENT_READ", class) =>
            {
                Ok(())
            }
            _ => Err(Error::Forbidden),
        }
    }
}
impl Actor {
    pub fn call_attendance(
        &self,
        class: &Class,
        lesson: Option<&attendance::Lesson>,
    ) -> Result<()> {
        if self.profile.school_id != class.school_id
            || self.year().is_some_and(|y| *y != class.academic_year_id)
            || lesson.is_some_and(|l| l.class_group_id != class.id)
        {
            return Err(Error::Forbidden);
        }
        let mut scopes = self.scopes("ATTENDANCE_RECORD", &class.academic_year_id);
        let permitted = match (self.profile.kind, lesson) {
            (Kind::Staff, _) if self.class_access("ATTENDANCE_RECORD", class) => true,
            (Kind::Staff, Some(l)) => scopes.any(|s| match s {
                Scope::LessonSession {
                    lesson_session_id,
                    class_group_id,
                    class_subject_id,
                } => {
                    *lesson_session_id == l.id
                        && *class_group_id == class.id
                        && *class_subject_id == l.class_subject_id
                }
                Scope::Subject {
                    grade_level_id,
                    class_group_id,
                    subject_id,
                } => {
                    *grade_level_id == class.grade_level_id
                        && class_group_id.as_ref().is_none_or(|id| *id == class.id)
                        && subject_id
                            .as_ref()
                            .is_none_or(|id| id == l.subject_id.as_str())
                }
                _ => false,
            }),
            (Kind::Teacher, Some(l)) => {
                (l.timetable_teacher_ids.is_empty()
                    || l.timetable_teacher_ids.contains(&self.profile.actor_id))
                    && self.teaching.iter().any(|s| {
                        s.offering == l.class_subject_id
                            && s.class == class.id
                            && s.year == class.academic_year_id
                    })
            }
            (Kind::Teacher, None) => scopes.any(
                |s| matches!(s,Scope::ClassGroup{class_group_id} if *class_group_id==class.id),
            ),
            _ => false,
        };
        if permitted {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
}
impl Actor {
    pub fn manage_guardian(&self) -> Result<()> {
        if self.profile.kind == Kind::Staff
            && self.profile.grants.iter().any(|g| {
                g.permission == "PARENT_MANAGE"
                    && g.academic_year_id
                        .as_ref()
                        .is_none_or(|y| self.year() == Some(y))
                    && g.scopes.iter().any(|s| matches!(s, Scope::School))
            })
        {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }

    pub fn require_guardian(&self) -> Result<&ActorId> {
        if self.profile.kind == Kind::Guardian {
            Ok(&self.profile.actor_id)
        } else {
            Err(Error::Forbidden)
        }
    }

    pub fn require_child(&self, student: &StudentId) -> Result<()> {
        self.require_guardian()?;
        if self.profile.grants.iter().any(|g| {
            g.permission == "GUARDIAN_SELF_READ"
                && g.scopes
                    .iter()
                    .any(|s| matches!(s, Scope::Student{student_id} if student_id==student))
        }) {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
}

/// Build relationship grants from the current links inside this request's transaction.
pub fn bind_guardian(
    profile: &mut Profile,
    guardian: &family::Guardian,
    linked: Vec<StudentId>,
) -> Result<()> {
    if profile.kind != Kind::Guardian
        || profile.actor_id != guardian.id
        || profile.school_id != guardian.school_id
        || guardian.subject_id.as_ref() != Some(&profile.subject_id)
        || !guardian.has_access
    {
        return Err(Error::Forbidden);
    }
    profile.grants.clear();
    profile.grants.push(Grant {
        permission: "WORKSPACE_ACCESS".into(),
        source: "relationship".into(),
        scopes: vec![Scope::School],
        academic_year_id: None,
        starts_at: None,
        ends_at: None,
    });
    if !linked.is_empty() {
        let scopes: Vec<_> = linked
            .into_iter()
            .map(|student_id| Scope::Student { student_id })
            .collect();
        for permission in [
            "GUARDIAN_SELF_READ",
            "ATTENDANCE_READ",
            "STUDENT_READ",
            "ENROLLMENT_READ",
            "CLASS_READ",
        ] {
            profile.grants.push(Grant {
                permission: permission.into(),
                source: "relationship".into(),
                scopes: scopes.clone(),
                academic_year_id: None,
                starts_at: None,
                ends_at: None,
            });
        }
    }
    Ok(())
}
pub struct PlatformAccess(platform::Operator);
impl PlatformAccess {
    pub fn bind(principal: &Principal, operator: platform::Operator) -> Result<Self> {
        if !operator.is_active
            || principal.teacher_scope.is_some()
            || principal.subject != operator.subject_id
        {
            return Err(Error::Unauthorized);
        }
        Ok(Self(operator))
    }
    pub fn operator(&self) -> &platform::Operator {
        &self.0
    }
    pub fn has(&self, action: &str) -> bool {
        self.0.permissions.iter().any(|a| a == action)
    }
    pub fn require(&self, actions: &[&str]) -> Result<()> {
        if actions.iter().any(|a| self.has(a)) {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
}
impl Actor {
    pub fn catalog(&self, years: bool) -> Result<()> {
        if self.profile.kind == Kind::Teacher
            || self.profile.grants.iter().any(|grant| {
                grant.permission == "WORKSPACE_ACCESS"
                    || (years && grant.permission == "SCHOOL_LIFECYCLE_MANAGE")
            })
        {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
}
impl Actor {
    pub fn require_staff(&self, school: &SchoolId) -> Result<()> {
        if self.profile.kind == Kind::Staff && self.profile.school_id == *school {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
    pub fn school_grant(&self, permission: &str) -> bool {
        self.profile.grants.iter().any(|g| {
            g.permission == permission
                && g.academic_year_id
                    .as_ref()
                    .is_none_or(|y| Some(y) == self.year())
                && g.scopes.iter().any(|s| matches!(s, Scope::School))
        })
    }
    pub fn class_visible(&self, c: &Class) -> bool {
        matches!(self.profile.kind, Kind::Staff | Kind::Teacher)
            && [
                "CLASS_READ",
                "ACADEMIC_PROGRAM_READ",
                "ACADEMIC_PROGRAM_MANAGE",
                "GRADE_MANAGE",
                "ATTENDANCE_RECORD",
                "CLASS_LOGBOOK_MANAGE",
                "DISCIPLINE_CREATE",
                "GRADE_READ",
                "CLASS_LOGBOOK_READ",
                "ATTENDANCE_READ",
            ]
            .into_iter()
            .any(|p| self.class_access(p, c))
    }
}
#[derive(Default)]
pub struct StudentScope {
    pub all: bool,
    pub ids: Vec<StudentId>,
    pub classes: Vec<ClassId>,
}
impl Actor {
    pub fn school_for_year(&self, permission: &str, year: &YearId) -> bool {
        self.scopes(permission, year)
            .any(|scope| matches!(scope, Scope::School))
    }
    pub fn student_scope(
        &self,
        permission: &str,
        year: &YearId,
        classes: &[Class],
    ) -> StudentScope {
        let mut scope = StudentScope::default();
        for s in self.scopes(permission, year) {
            match s {
                Scope::School => scope.all = true,
                Scope::All { grain } if grain == "student" => scope.all = true,
                Scope::Student { student_id } => scope.ids.push(student_id.clone()),
                _ => {}
            }
        }
        if !scope.all {
            scope.classes = classes
                .iter()
                .filter(|c| c.academic_year_id == *year && self.class_access(permission, c))
                .map(|c| c.id.clone())
                .collect();
        }
        scope
    }
}
impl PlatformAccess {
    pub fn delegate(&self, target: &ActorId, permissions: &[String]) -> Result<()> {
        self.require(&["PLATFORM_USER_MANAGE"])?;
        if self.0.id == *target {
            return Err(Error::Conflict(
                "PLATFORM_USER_SELF_EDIT",
                "Another operator must change your permissions or active status".into(),
            ));
        }
        if permissions.iter().any(|action| !self.has(action)) {
            return Err(Error::Forbidden);
        }
        Ok(())
    }
}

pub fn current_staff(p: &Profile, member: &catalog::StaffMember) -> bool {
    p.kind == Kind::Staff
        && member.school_id == p.school_id
        && member.id == p.actor_id
        && member.account_kind == "human"
        && member.is_active
        && member.subject_id.as_ref() == Some(&p.subject_id)
}

impl Actor {
    /// Build both the public grant snapshot and exact lesson authority from live assignments.
    pub fn bind_teacher(
        &mut self,
        teacher: &teaching::Teacher,
        homerooms: &[ClassId],
        subjects: Vec<teaching::AssignedSubject>,
    ) -> Result<()> {
        let p = &mut self.profile;
        if p.kind != Kind::Teacher
            || p.school_id != teacher.school_id
            || p.actor_id != teacher.id
            || teacher.subject_id.as_ref() != Some(&p.subject_id)
            || !teacher.is_active
            || subjects.iter().any(|s| Some(&s.year) != self.year.as_ref())
        {
            return Err(Error::Forbidden);
        }
        let mut scopes: Vec<_> = subjects
            .iter()
            .map(|s| Scope::Subject {
                grade_level_id: s.grade.clone(),
                class_group_id: Some(s.class.clone()),
                subject_id: Some(s.subject.to_string()),
            })
            .collect();
        let subject_count = scopes.len();
        scopes.extend(
            homerooms
                .iter()
                .cloned()
                .map(|class_group_id| Scope::ClassGroup { class_group_id }),
        );
        self.teaching = subjects;
        p.grants.clear();
        for permission in [
            "ACADEMIC_PROGRAM_READ",
            "ACADEMIC_CATALOG_READ",
            "STUDENT_READ",
            "ENROLLMENT_READ",
            "DISCIPLINE_READ",
            "DISCIPLINE_CREATE",
            "ATTENDANCE_READ",
            "ATTENDANCE_RECORD",
            "ASSESSMENT_READ",
            "ASSESSMENT_MANAGE",
            "GRADE_READ",
            "GRADE_MANAGE",
            "REPORT_CARD_READ",
            "REPORT_CARD_COMMENT",
            "CLASS_LOGBOOK_READ",
            "CLASS_LOGBOOK_MANAGE",
            "TIMETABLE_READ",
            "ATTACHMENT_READ",
            "CLASS_READ",
            "PERSONAL_COMMUNICATIONS_READ",
            "WORKSPACE_ACCESS",
        ] {
            let applicable = match permission {
                "ASSESSMENT_MANAGE"
                | "GRADE_MANAGE"
                | "CLASS_LOGBOOK_READ"
                | "CLASS_LOGBOOK_MANAGE" => &scopes[..subject_count],
                _ => &scopes[..],
            };
            if !applicable.is_empty() {
                p.grants.push(Grant {
                    permission: permission.into(),
                    source: "relationship".into(),
                    scopes: applicable.to_vec(),
                    academic_year_id: self.year.clone(),
                    starts_at: None,
                    ends_at: None,
                });
            }
        }
        Ok(())
    }
}
impl Actor {
    /// An indefinite placement can only carry authority the grantor holds indefinitely.
    pub fn delegate_staff(
        &self,
        assignment: &staff::Assignment,
        class: &Class,
        target: &Scope,
    ) -> Result<()> {
        self.require_staff(&class.school_id)?;
        if !self.school_grant("ACCESS_CONTROL_MANAGE")
            || self
                .year()
                .is_some_and(|y| *y != assignment.academic_year_id)
        {
            return Err(Error::Forbidden);
        }
        for permission in &assignment.permissions {
            let held=self.profile.grants.iter().any(|g|{
                g.permission==*permission && g.ends_at.is_none()
                  && g.academic_year_id.as_ref().is_none_or(|year| *year==assignment.academic_year_id)
                  && g.scopes.iter().any(|s| match s {
                    Scope::School=>true,
                    Scope::GradeLevel{grade_level_id} => *grade_level_id==class.grade_level_id,
                    Scope::ClassGroup{class_group_id} => *class_group_id==class.id,
                    Scope::Subject {grade_level_id,class_group_id,subject_id} => matches!(target,
                      Scope::Subject{subject_id:subject,..} if *grade_level_id==class.grade_level_id && class_group_id.as_ref().is_none_or(|id| *id==class.id) && (subject_id.is_none() || subject_id==subject)),
                    Scope::Assessment{assessment_id,..}=>assignment.assessment_id.as_ref()==Some(assessment_id),
Scope::LessonSession{lesson_session_id,..}=>assignment.lesson_session_id.as_ref()==Some(lesson_session_id),
                    Scope::All{grain}=>matches!(grain.as_str(),"class_group"|"grade_level"),
                    _=>false,
                  })
            });
            if !held {
                return Err(Error::Forbidden);
            }
        }
        Ok(())
    }
}
pub fn integration_allows(
    client: integration::Access,
    permission: Option<integration::Access>,
) -> bool {
    use integration::Access;
    matches!(permission, Some(Access::Read))
        || client == Access::Write && permission == Some(Access::Write)
}
pub fn bind_owner(p: &mut Profile, school: &School, assurance: Assurance) -> Result<()> {
    if p.kind != Kind::Staff || school.id != p.school_id {
        return Err(Error::Forbidden);
    }
    p.grants.retain(|g| g.source != "owner");
    if school.owner_subject_id.as_ref() != Some(&p.subject_id) {
        return Ok(());
    }
    p.grants = include_str!("../../../compatibility/owner-grants.txt")
        .lines()
        .filter_map(|line| {
            let (permission, level) = line.split_once(' ')?;
            let admitted = matches!(
                permission,
                "SERVICE_ACCOUNT_READ" | "SERVICE_ACCOUNT_MANAGE"
            ) || match level {
                "standard" => true,
                "verified" => matches!(assurance, Assurance::Verified | Assurance::Strong),
                "strong" => matches!(assurance, Assurance::Strong),
                _ => false,
            };
            admitted.then(|| Grant {
                permission: permission.into(),
                scopes: vec![Scope::School],
                source: "owner".into(),
                academic_year_id: None,
                starts_at: None,
                ends_at: None,
            })
        })
        .collect();
    Ok(())
}
pub fn meets_assurance(permission: &str, assurance: Assurance) -> bool {
    include_str!("../../../compatibility/owner-grants.txt")
        .lines()
        .filter_map(|line| line.split_once(' '))
        .find(|(name, _)| *name == permission)
        .is_some_and(|(_, level)| match level {
            "standard" => true,
            "verified" => assurance != Assurance::Standard,
            "strong" => assurance == Assurance::Strong,
            _ => false,
        })
}
impl Actor {
    pub fn assessment_access(
        &self,
        key: &str,
        class: &Class,
        offering: &teaching::ClassSubject,
        sheet: Option<&assessments::Sheet>,
    ) -> bool {
        if self.year().is_some_and(|y| *y != class.academic_year_id)
            || self.profile.school_id != class.school_id
            || offering.class_group_id != class.id
        {
            return false;
        }
        if self.profile.kind == Kind::Teacher
            && matches!(key, "ASSESSMENT_READ" | "GRADE_READ" | "TIMETABLE_READ")
        {
            return self.class_access(key, class);
        }
        self.offering_access(
            key,
            class,
            offering,
            sheet.and_then(|s| s.lesson_session_id.as_ref()),
        ) || (self.profile.kind == Kind::Staff
            && self
                .scopes(key, &class.academic_year_id)
                .any(|scope| match scope {
                    Scope::Assessment {
                        assessment_id,
                        class_group_id,
                        class_subject_id,
                    } => sheet.is_some_and(|s| {
                        s.id == *assessment_id
                            && *class_group_id == class.id
                            && *class_subject_id == offering.id
                    }),
                    Scope::All { grain } => grain == "assessment",
                    _ => false,
                }))
    }
    pub fn offering_access(
        &self,
        key: &str,
        class: &Class,
        offering: &teaching::ClassSubject,
        lesson: Option<&LessonId>,
    ) -> bool {
        if class.school_id != self.profile.school_id
            || class.id != offering.class_group_id
            || self
                .year()
                .is_some_and(|year| year != &class.academic_year_id)
        {
            return false;
        }
        match self.profile.kind {
            Kind::Teacher => {
                matches!(
                    key,
                    "CLASS_LOGBOOK_MANAGE"
                        | "CLASS_LOGBOOK_READ"
                        | "ASSESSMENT_MANAGE"
                        | "GRADE_MANAGE"
                        | "REPORT_CARD_COMMENT"
                ) && self.teaching.iter().any(|s| {
                    s.offering == offering.id
                        && s.class == class.id
                        && s.year == class.academic_year_id
                        && s.subject == offering.subject_id
                })
            }
            Kind::Staff => {
                self.class_access(key, class)
                    || self.scopes(key, &class.academic_year_id).any(|s| match s {
                        Scope::LessonSession {
                            lesson_session_id,
                            class_group_id,
                            class_subject_id,
                        } => {
                            lesson == Some(lesson_session_id)
                                && *class_group_id == class.id
                                && *class_subject_id == offering.id
                        }
                        Scope::Subject {
                            grade_level_id,
                            class_group_id,
                            subject_id,
                        } => {
                            *grade_level_id == class.grade_level_id
                                && class_group_id.as_ref().is_none_or(|id| *id == class.id)
                                && subject_id
                                    .as_ref()
                                    .is_none_or(|id| id == offering.subject_id.as_str())
                        }
                        Scope::All { grain } => grain == "subject",
                        _ => false,
                    })
            }
            _ => false,
        }
    }
}
impl Actor {
    pub fn grade_access(&self, permission: &str, grade: &GradeId, year: &YearId) -> bool {
        self.year().is_none_or(|y| y == year)
            && self.scopes(permission, year).any(|scope| match scope {
                Scope::School => true,
                Scope::GradeLevel { grade_level_id } => grade_level_id == grade,
                Scope::All { grain } => grain == "grade_level",
                _ => false,
            })
    }
}
impl Actor {
    pub fn report_access(&self, permission: &str, class: &Class, student: &StudentId) -> bool {
        if class.school_id != self.profile.school_id
            || self.year().is_some_and(|y| *y != class.academic_year_id)
        {
            return false;
        }
        self.class_access(permission, class)
            || self
                .scopes(permission, &class.academic_year_id)
                .any(|s| match s {
                    Scope::Student { student_id } => student == student_id,
                    Scope::All { grain } => grain == "student",
                    _ => false,
                })
    }
    pub fn report_comment(
        &self,
        class: &Class,
        student: &StudentId,
        section: Option<&results::Section>,
    ) -> bool {
        const KEY: &str = "REPORT_CARD_COMMENT";
        match self.profile.kind {
            Kind::Staff => self.report_access(KEY, class, student),
            Kind::Teacher if self.report_access(KEY, class, student) => match section {
                Some(s) if s.section_kind == "subject" => self.teaching.iter().any(|target| {
                    target.class == class.id
                        && target.year == class.academic_year_id
                        && s.class_subject_id.as_ref() == Some(&target.offering)
                        && s.subject_id.as_ref() == Some(&target.subject)
                }),
                _ => self.scopes(KEY, &class.academic_year_id).any(
                    |s| matches!(s,Scope::ClassGroup{class_group_id} if *class_group_id==class.id),
                ),
            },
            _ => false,
        }
    }
}
impl Actor {
    pub fn can_manage_asset(&self) -> bool {
        self.profile.kind == Kind::Staff && self.school_grant("SCHOOL_LIFECYCLE_MANAGE")
    }
    pub fn file_owner(&self, kind: &str, id: &str, published: bool) -> bool {
        let staff = self.profile.kind == Kind::Staff;
        let own = self.profile.actor_id.as_str() == id;
        match kind {
            "staff" => {
                staff
                    && (own
                        || self.school_grant("STAFF_MANAGE")
                        || published && self.school_grant("STAFF_READ"))
            }
            "teacher" => {
                own && self.profile.kind == Kind::Teacher
                    || staff
                        && (self.school_grant("ACCESS_CONTROL_MANAGE")
                            || published && self.school_grant("STAFF_READ"))
            }
            "guardian" => {
                own && self.profile.kind == Kind::Guardian
                    || staff
                        && (self.school_grant("PARENT_MANAGE")
                            || published && self.school_grant("PARENT_READ"))
            }
            _ => false,
        }
    }
}
impl Actor {
    pub fn document(&self, v: &documents::Projection, class: Option<&Class>, issue: bool) -> bool {
        let p = self.profile();
        if p.kind == Kind::Guardian {
            return !issue
                && v.status == "ready"
                && v.student_id
                    .as_ref()
                    .is_some_and(|id| self.require_child(id).is_ok());
        }
        if p.kind == Kind::Student || p.kind == Kind::Teacher && !issue && v.status != "ready" {
            return false;
        }
        let permitted = |perm: &str| {
            self.school_for_year(perm, &v.academic_year_id)
                || class.is_some_and(|c| {
                    self.class_access(perm, c)
                        || v.student_id
                            .as_ref()
                            .is_some_and(|id| self.report_access(perm, c, id))
                })
        };
        if v.template_key == "teacher-timetable.v1" {
            return if p.kind == Kind::Teacher {
                v.source_id == p.actor_id.as_str() && self.year() == Some(&v.academic_year_id)
            } else {
                permitted("TIMETABLE_READ")
            };
        }
        match v.template_key.as_str() {
            "class-roster.v1" => permitted("CLASS_READ"),
            "class-timetable.v1" => permitted("TIMETABLE_READ"),
            "attendance-sheet.v1" => permitted("ATTENDANCE_READ"),
            "logbook.v1" => permitted("CLASS_LOGBOOK_READ"),
            "report-card.v1" | "annual-report-card.v1" => {
                p.kind == Kind::Staff
                    && (permitted("REPORT_CARD_EXPORT") || !issue && permitted("REPORT_CARD_READ"))
            }
            "annual-transcript.v1" => p.kind == Kind::Staff && permitted("REPORT_CARD_READ"),
            "incident-report.v1" => p.kind == Kind::Staff && permitted("DISCIPLINE_READ"),
            "invoice.v1" | "receipt.v1" | "settlement-quittance.v1" | "payment-reminder.v1" => {
                p.kind == Kind::Staff && permitted("PAYMENT_READ")
            }
            "account-statement.v1" => p.kind == Kind::Staff && permitted("FINANCIAL_REPORT_READ"),
            _ => {
                p.kind == Kind::Staff
                    && ["ENROLLMENT_READ", "STUDENT_MANAGE", "STUDENT_READ"]
                        .iter()
                        .any(|k| permitted(k))
            }
        }
    }
}
impl Actor {
    pub fn school_calendar(&self, event: &school_life::CalendarEntry) -> Result<()> {
        self.require_staff(&event.school_id)?;
        if self.year().is_some_and(|y| y != &event.academic_year_id)
            || !self.school_for_year("SCHOOL_CONFIGURE", &event.academic_year_id)
        {
            return Err(Error::Forbidden);
        }
        Ok(())
    }
    pub fn note_access(&self, note: &school_life::Note, write: bool) -> bool {
        let p = self.profile();
        if p.kind != Kind::Staff || p.school_id != note.school_id {
            return false;
        }
        let grant = if write {
            "STUDENT_NOTE_MANAGE"
        } else {
            "STUDENT_NOTE_READ"
        };
        let administrator = p
            .grants
            .iter()
            .any(|g| g.source == "owner" && g.permission == grant);
        administrator
            || note.visibility != "admin_only" && (!write || note.author_staff_id == p.actor_id)
    }
    pub fn calendar_reader(&self) -> bool {
        let p = self.profile();
        match p.kind {
            Kind::Guardian => p
                .grants
                .iter()
                .any(|g| g.permission == "GUARDIAN_SELF_READ" && !g.scopes.is_empty()),
            Kind::Staff | Kind::Teacher => p
                .grants
                .iter()
                .any(|g| g.permission == "TIMETABLE_READ" && !g.scopes.is_empty()),
            Kind::Student => false,
        }
    }
}
impl Actor {
    pub fn feedback_access(&self, permission: &str) -> Result<()> {
        if self.profile.kind == Kind::Staff && self.school_grant(permission) {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
    pub fn feedback_reader(&self) -> Result<()> {
        if [
            "FAMILY_FEEDBACK_CAMPAIGN_READ",
            "FAMILY_FEEDBACK_CAMPAIGN_MANAGE",
            "FAMILY_FEEDBACK_PUBLISH",
            "FAMILY_FEEDBACK_MODERATE",
        ]
        .iter()
        .any(|key| self.feedback_access(key).is_ok())
        {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
    pub fn feedback_moderator(&self, teacher: &teaching::Teacher) -> Result<()> {
        if teacher.school_id != self.profile.school_id
            || teacher.subject_id.as_ref() == Some(&self.profile.subject_id)
        {
            return Err(Error::Forbidden);
        }
        self.feedback_access("FAMILY_FEEDBACK_MODERATE")
    }
}
impl Actor {
    pub fn require_student_in_year(
        &self,
        permission: &str,
        student: &StudentId,
        year: &YearId,
        classes: &[Class],
        placements: &[Enrollment],
    ) -> Result<()> {
        self.require_staff(&self.profile.school_id)?;
        let scope = self.student_scope(permission, year, classes);
        if self.year().is_none_or(|selected| year == selected)
            && (scope.all
                || scope.ids.contains(student)
                || placements.iter().any(|row| {
                    row.active()
                        && row.student_id == *student
                        && row.academic_year_id == *year
                        && scope.classes.contains(&row.class_group_id)
                }))
        {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
    pub fn auto_billing(&self, year: Option<&YearId>) -> bool {
        self.profile.kind==Kind::Staff&&self.school_grant("FINANCIAL_CATALOG_MANAGE")&&self.profile.grants.iter().any(|g|g.permission=="PAYMENT_RECORD"&&year.is_none_or(|y|g.academic_year_id.as_ref().is_none_or(|id|y==id))
            && g.scopes.iter().any(|s|matches!(s,Scope::School)||matches!(s,Scope::All{grain} if matches!(grain.as_str(),"student"|"class_group"|"grade_level"))))
    }
}
