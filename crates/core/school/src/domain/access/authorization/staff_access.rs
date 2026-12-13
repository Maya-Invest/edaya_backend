use super::*;
use crate::domain::{
    academics::{catalog, teaching},
    people::staff,
};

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

pub fn bind_owner(p: &mut Profile, school: &School, assurance: Assurance) -> Result<()> {
    if p.kind != Kind::Staff || school.id != p.school_id {
        return Err(Error::Forbidden);
    }
    p.grants.retain(|g| g.source != "owner");
    if school.owner_subject_id.as_ref() != Some(&p.subject_id) {
        return Ok(());
    }
    p.grants = include_str!("../../../../../../../data/catalogs/owner-grants.txt")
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
    include_str!("../../../../../../../data/catalogs/owner-grants.txt")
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
