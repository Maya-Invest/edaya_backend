use super::*;
use crate::domain::school_life::attendance;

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
