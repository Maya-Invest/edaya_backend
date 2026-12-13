pub mod generation;
pub(crate) mod scheduling;
pub(crate) mod student;

use crate::request::body;
use crate::response::render;
use edaya_school::domain::timetable::calendar::{Change, Dates};
use edaya_school::domain::{
    ActorId, ClassId, Error, Instant, LessonId, OfferingId, Result, YearId,
};
use edaya_school::{
    ports::assessments::Assessments,
    services::{
        Session,
        timetable::calendar::{self, For},
    },
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ByTeacher {
    teacher_id: ActorId,
    class_group_id: Option<ClassId>,
    class_subject_id: Option<OfferingId>,
    #[serde(flatten)]
    days: Dates,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ByClass {
    class_group_id: ClassId,
    #[serde(flatten)]
    days: Dates,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Year {
    academic_year_id: YearId,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cancel {
    lesson_session_id: LessonId,
}

pub(crate) fn handle(
    repo: &impl Assessments,
    session: &Session,
    path: &str,
    mut input: Value,
    now: Instant,
) -> Result<Value> {
    for key in ["startDate", "endDate"] {
        if let Some(value) = input[key].as_str()
            && let Ok(date) = value.parse::<Instant>()
        {
            input[key] = json!(date.date_naive());
        }
    }
    let change = match path {
        "/core/queries/get-class-group-timetable" => {
            let q: ByClass = body(input)?;
            let events =
                calendar::timetable(repo, session, For::Class(&q.class_group_id), q.days, now)?;
            return Ok(
                json!({"classGroupId":q.class_group_id,"startDate":q.days.start_date,"endDate":q.days.end_date,"events":events}),
            );
        }
        "/core/queries/get-teacher-timetable" => {
            let q: ByTeacher = body(input)?;
            let events =
                calendar::timetable(repo, session, For::Teacher(&q.teacher_id), q.days, now)?;
            return Ok(
                json!({"teacherId":q.teacher_id,"startDate":q.days.start_date,"endDate":q.days.end_date,"events":events}),
            );
        }
        "/core/queries/get-student-session-history" => {
            let year: Year = body(input.clone())?;
            let q: edaya_school::domain::read_models::home::Schedule = body(input)?;
            return render(calendar::student_history(
                repo,
                &session.actor,
                q.student_id,
                &year.academic_year_id,
                Dates {
                    start_date: q.start_date,
                    end_date: q.end_date,
                },
                now,
            )?);
        }
        "/core/queries/get-teacher-session-history" => {
            let year: Year = body(input.clone())?;
            let q: ByTeacher = body(input)?;
            let query = calendar::TeacherHistory {
                teacher: q.teacher_id,
                year: year.academic_year_id,
                days: q.days,
                class: q.class_group_id,
                subject: q.class_subject_id,
            };
            return render(calendar::teacher_history(repo, session, query, now)?);
        }
        "/core/commands/cancel-lesson-session" => {
            Change::Cancel(body::<Cancel>(input)?.lesson_session_id)
        }
        "/core/commands/reschedule-occurrence" => Change::Reschedule(body(input)?),
        "/core/commands/update-lesson-session" => Change::Edit(body(input)?),
        _ => return Err(Error::Missing),
    };
    render(calendar::revise(repo, &session.actor, change, now)?)
}
