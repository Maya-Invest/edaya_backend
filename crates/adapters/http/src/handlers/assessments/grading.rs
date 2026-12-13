use crate::request::body;
use crate::response::render;
use crate::shared::filtering;
use crate::shared::serialization;
use edaya_school::domain::assessments::grading::ScopeKey;
use edaya_school::domain::{Error, Instant, Result};
use edaya_school::{
    ports::assessments::Grading,
    services::{Session, assessments::grading as app},
};
use serde_json::{Value, json};

pub(crate) fn accepts(method: &str, path: &str) -> bool {
    path.starts_with("/core/entities/grade-scales/")
        || path.starts_with("/core/entities/report-modules/")
        || method == "POST"
            && matches!(
                path,
                "/core/queries/get-report-configuration"
                    | "/core/commands/configure-grade-scale"
                    | "/core/commands/configure-grading"
                    | "/core/commands/retry-grading"
                    | "/core/commands/configure-report-settings"
                    | "/core/commands/configure-report-modules"
            )
}

fn configuration(page: app::Configuration) -> Result<Value> {
    let mut items = vec![];
    for s in page.subjects {
        let mut subject = render(&s)?;
        if let Some(name) = page.names.get(&s.category_id) {
            subject["categoryName"] = json!(name)
        }
        items.push(subject)
    }
    Ok(
        json!({"gradeLevelId":page.grade,"academicYearId":page.settings.academic_year_id,"subjects":items,"modules":page.modules,"settings":page.settings}),
    )
}

pub(crate) fn handle(
    repo: &impl Grading,
    session: &Session,
    method: &str,
    path: &str,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let actor = &session.actor;
    if let Some(action) = path.strip_prefix("/core/entities/report-modules/") {
        return filtering::resource(
            serialization::rows(app::report_modules(repo, actor)?)?,
            method,
            action,
            input,
            &[
                "id",
                "schoolId",
                "gradeLevelId",
                "academicYearId",
                "name",
                "shortName",
                "order",
                "weightingMode",
                "createdAt",
            ],
        );
    }
    if let Some(action) = path.strip_prefix("/core/entities/grade-scales/") {
        return filtering::resource(
            serialization::rows(app::scales(repo, actor)?)?,
            method,
            action,
            input,
            &[
                "id",
                "schoolId",
                "isDefault",
                "name",
                "shortName",
                "createdAt",
                "intervalConvention",
            ],
        );
    }
    match path {
        "/core/queries/get-report-configuration" => {
            let key: ScopeKey = body(input)?;
            configuration(app::read(
                repo,
                actor,
                &key.grade_level_id,
                &key.academic_year_id,
            )?)
        }
        "/core/commands/configure-grade-scale" => {
            render(app::scale(repo, actor, body(input)?, now)?)
        }
        "/core/commands/configure-grading" | "/core/commands/retry-grading" => render(app::policy(
            repo,
            actor,
            body(input)?,
            path.ends_with("retry-grading"),
            now,
        )?),
        "/core/commands/configure-report-settings" | "/core/commands/configure-report-modules" => {
            configuration(app::configure(
                repo,
                actor,
                body(input)?,
                path.ends_with("modules"),
                now,
            )?)
        }
        _ => Err(Error::Missing),
    }
}
