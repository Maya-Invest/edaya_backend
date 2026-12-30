pub(crate) mod grading;

use crate::request::body;
use crate::response::render;
use crate::shared::entities;
use crate::shared::filtering;
use crate::shared::serialization;
use edaya_school::domain::assessments::Action;
use edaya_school::domain::{ClassId, Error, Instant, OfferingId, Result, StudentId, YearId};
use edaya_school::{
    ports::assessments::Assessments,
    services::{Session, assessments as app},
};
use serde_json::{Value, json};

pub(crate) fn accepts(method: &str, path: &str) -> bool {
    path.starts_with("/core/entities/assessments/")
        || path.starts_with("/core/entities/assessment-results/")
        || method == "POST"
            && matches!(
                path,
                "/core/commands/create-assessment"
                    | "/core/commands/update-assessment"
                    | "/core/commands/complete-assessment"
                    | "/core/commands/submit-assessment-marks"
                    | "/core/commands/record-assessment-results"
                    | "/core/commands/record-assessment-result"
                    | "/core/commands/record-assessment-result-compliance"
                    | "/core/commands/request-assessment-marks-correction"
                    | "/core/commands/revise-assessment-marks-correction"
                    | "/core/commands/approve-assessment-marks-correction"
                    | "/core/commands/reject-assessment-marks-correction"
                    | "/core/commands/withdraw-assessment-marks-correction"
                    | "/core/commands/remove-assessment"
                    | "/core/commands/list-class-subject-assessment-results-for-period"
                    | "/core/queries/get-teacher-evaluation-list"
                    | "/core/queries/get-assessment-editor-context"
                    | "/core/queries/get-teacher-subject-period-summary"
                    | "/core/queries/get-guardian-assessment-result"
                    | "/core/queries/get-assessment-marks-review"
                    | "/core/queries/list-assessment-marks-reviews"
            )
}

fn permissions(p: app::Permissions) -> Value {
    json!({"approve":p.review,"reject":p.review,"withdraw":p.withdraw})
}

pub(crate) fn ranked(mut row: Value, rank: Option<(usize, usize)>) -> Value {
    if let Some((n, size)) = rank {
        row["rank"] = json!(n);
        row["participantCount"] = json!(size);
    }
    row
}

fn review(page: app::ReviewPage) -> Result<Value> {
    let students = page
        .students
        .iter()
        .map(|s| json!({"id":s.id,"firstName":s.first_name,"lastName":s.last_name}))
        .collect::<Vec<_>>();
    let mut results = vec![];
    for m in &page.results {
        results.push(ranked(render(m)?, page.ranks.get(&m.id).copied()))
    }
    let mut corrections = vec![];
    for (row, p) in page.corrections {
        let mut value = render(row)?;
        value["allowedActions"] = permissions(p);
        corrections.push(value)
    }
    let mut out = json!({"assessment":page.sheet,"students":students,"results":results,"missingStudentIds":page.missing,"publishedResultIds":page.published,"corrections":corrections,"allowedActions":{"submit":page.submit,"requestCorrection":page.request}});
    if let Some(policy) = page.policy {
        out["gradingPolicy"] = render(policy)?
    }
    Ok(out)
}

fn queue(page: app::Queue) -> Value {
    let items=page.items.into_iter().map(|(row,sheet,allowed)|json!({"correction":row,"assessment":sheet,"allowedActions":permissions(allowed)})).collect::<Vec<_>>();
    json!({"items":items,"total":page.total,"offset":page.offset,"limit":page.limit})
}

fn editor(data: app::Editor) -> Value {
    let marks = data
        .marks
        .into_iter()
        .map(
            |(id, count, results)| json!({"assessmentId":id,"rosterCount":count,"results":results}),
        )
        .collect::<Vec<_>>();
    json!({"assessmentsRaw":data.sheets,"classSubjectsRaw":data.program.offerings,"subjectsRaw":data.program.subjects,"classSize":data.size,"markResults":marks})
}

fn evaluations(data: app::Evaluations) -> Value {
    let sheets=data.sheets.into_iter().map(|(s,n)|{
 let mut item=json!({"id":s.id,"title":s.title,"kind":s.kind,"maxScore":s.max_score,"coefficient":s.coefficient,"gradedCount":n});
 for (field,v) in [("startsAt",s.starts_at),("dueAt",s.due_at)]{if let Some(date)=v{item[field]=json!(date.to_rfc3339_opts(chrono::SecondsFormat::Millis,true))}}
 item
 }).collect::<Vec<_>>();
    json!({"classGroupId":data.class,"subjectName":data.name,"totalStudents":data.total,"assessments":sheets})
}

fn summary(data: app::Summary, offer: &OfferingId, period: &str) -> Result<Value> {
    let sheets = data
        .sheets
        .iter()
        .map(|s| (s.id.as_str(), s))
        .collect::<std::collections::HashMap<_, _>>();
    let mut students = vec![];
    for row in data.students {
        let mut contributions = vec![];
        for mark in row.results {
            let s = sheets
                .get(mark.assessment_id.as_str())
                .ok_or(Error::Storage)?;
            contributions.push(ranked(json!({"assessmentId":s.id,"title":s.title,"coefficient":s.coefficient,"maxScore":s.max_score,"score":mark.score,"designation":mark.designation,"grading":mark.calculation}),data.ranks.get(&mark.id).copied()))
        }
        let student = row.student;
        students.push(ranked(json!({"studentId":student.id,"firstName":student.first_name,"lastName":student.last_name,"average":row.average,"grading":row.calculation,"contributions":contributions,"comment":null}),data.standings.get(student.id.as_str()).copied()))
    }
    Ok(
        json!({"classSubjectId":offer,"classGroupId":data.class,"periodId":period,"calculationReady":data.ready,"cohortComplete":data.complete,"students":students}),
    )
}

pub(crate) fn handle(
    repo: &impl Assessments,
    session: &Session,
    method: &str,
    path: &str,
    mut input: Value,
    now: Instant,
) -> Result<Value> {
    let actor = &session.actor;
    if let Some(key) = path.strip_prefix("/core/entities/assessments/") {
        return filtering::resource(
            serialization::rows(app::sheets(repo, actor)?)?,
            method,
            key,
            input,
            &[
                "id",
                "classGroupId",
                "classSubjectId",
                "periodId",
                "title",
                "kind",
                "maxScore",
                "coefficient",
                "description",
                "lessonSessionId",
                "startsAt",
                "endsAt",
                "dueAt",
                "completedAt",
                "marksStatus",
                "marksRevision",
                "createdAt",
            ],
        );
    }
    if let Some(key) = path.strip_prefix("/core/entities/assessment-results/") {
        return filtering::resource(
            serialization::rows(app::marks(repo, actor)?)?,
            method,
            key,
            input,
            &[
                "id",
                "studentId",
                "assessmentId",
                "revision",
                "score",
                "designation",
                "status",
                "notes",
                "createdBy",
                "createdAt",
            ],
        );
    }
    entities::dated(
        &mut input,
        &[
            "startsAt",
            "endsAt",
            "dueAt",
            "completedAt",
            "createdAt",
            "from",
            "to",
        ],
    )?;
    let id = |name: &str| {
        input[name]
            .as_str()
            .ok_or(Error::Invalid("Missing identifier"))
    };
    match path {
        "/core/commands/create-assessment" => render(app::create(repo, actor, body(input)?, now)?),
        "/core/commands/update-assessment" => render(app::update(repo, actor, body(input)?, now)?),
        "/core/commands/complete-assessment" => {
            render(app::complete(repo, actor, body(input)?, now)?)
        }
        "/core/commands/submit-assessment-marks" => {
            render(app::submit(repo, actor, body(input)?, now)?)
        }
        "/core/commands/record-assessment-results" => {
            render(app::record(repo, actor, body(input)?, now)?)
        }
        "/core/commands/record-assessment-result" => {
            render(app::single(repo, actor, body(input)?, false, now)?)
        }
        "/core/commands/record-assessment-result-compliance" => {
            render(app::single(repo, actor, body(input)?, true, now)?)
        }
        "/core/commands/request-assessment-marks-correction" => {
            render(app::request(repo, actor, body(input)?, false, now)?)
        }
        "/core/commands/revise-assessment-marks-correction" => {
            render(app::request(repo, actor, body(input)?, true, now)?)
        }
        "/core/commands/approve-assessment-marks-correction" => render(app::decide(
            repo,
            actor,
            body(input)?,
            Action::Approve,
            now,
        )?),
        "/core/commands/reject-assessment-marks-correction" => {
            render(app::decide(repo, actor, body(input)?, Action::Reject, now)?)
        }
        "/core/commands/withdraw-assessment-marks-correction" => render(app::decide(
            repo,
            actor,
            body(input)?,
            Action::Withdraw,
            now,
        )?),
        "/core/commands/remove-assessment" => {
            app::remove(repo, actor, id("assessmentId")?)?;
            Ok(json!({"message":"remove-assessment completed"}))
        }
        "/core/commands/list-class-subject-assessment-results-for-period" => {
            render(app::period_marks(
                repo,
                actor,
                &OfferingId::new(id("classSubjectId")?)?,
                id("periodId")?,
            )?)
        }
        "/core/queries/get-assessment-marks-review" => {
            review(app::review(repo, actor, id("assessmentId")?)?)
        }
        "/core/queries/list-assessment-marks-reviews" => {
            Ok(queue(app::queue(repo, actor, body(input)?)?))
        }
        "/core/queries/get-assessment-editor-context" => Ok(editor(app::editor(
            repo,
            actor,
            &ClassId::new(id("classGroupId")?)?,
            id("periodId")?,
        )?)),
        "/core/queries/get-teacher-evaluation-list" => Ok(evaluations(app::evaluations(
            repo,
            actor,
            &YearId::new(id("academicYearId")?)?,
            &OfferingId::new(id("classSubjectId")?)?,
            id("periodId")?,
        )?)),
        "/core/queries/get-teacher-subject-period-summary" => {
            let offer = OfferingId::new(id("classSubjectId")?)?;
            let period = id("periodId")?;
            summary(
                app::summary(repo, actor, &offer, period, now)?,
                &offer,
                period,
            )
        }
        "/core/queries/get-guardian-assessment-result" => {
            let mark=app::child_result(repo,actor,&StudentId::new(id("studentId")?)?,id("assessmentId")?)?.map(|r|ranked(json!({"assessmentId":r.mark.assessment_id,"score":r.mark.score,"maxScore":r.maximum,"designation":r.mark.designation,"grading":r.mark.calculation,"originalEntry":r.mark.original_entry}),r.rank));
            Ok(json!({"mark":mark}))
        }
        _ => Err(Error::Missing),
    }
}
