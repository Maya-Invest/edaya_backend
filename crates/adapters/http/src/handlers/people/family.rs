use crate::request::body;
use crate::response::render;
use edaya_school::domain::{ActorId, Error, Result, SheetId, StudentId};
use edaya_school::ports::people::Families;
use edaya_school::{
    ports::people::Page,
    services::{Session, people::family::Choices},
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Default)]
struct Paging {
    #[serde(rename = "$limit")]
    limit: Option<u32>,
    #[serde(rename = "$offset", default)]
    offset: u32,
}

impl Paging {
    fn page(self) -> Result<Page> {
        let limit = self.limit.unwrap_or(50);
        if !(1..=500).contains(&limit) {
            return Err(Error::Invalid("Invalid list limit"));
        }
        Ok(Page {
            limit,
            offset: self.offset,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Records {
    student_id: StudentId,
    #[serde(flatten)]
    paging: Paging,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InList {
    #[serde(rename = "$in")]
    ids: Vec<SheetId>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sheets {
    id: InList,
    #[serde(flatten)]
    paging: Paging,
}

pub fn records(repo: &impl Families, session: &Session, input: Value) -> Result<Value> {
    let q: Records = body(input)?;
    let records = edaya_school::services::people::family::attendance(
        repo,
        &session.actor,
        &q.student_id,
        q.paging.page()?,
    )?;
    // The public attendance entity excludes workflow fields even if another
    // adapter supplies a richer record.
    let mut output = vec![];
    for row in records {
        let mut item = json!({"id":row.id,"schoolId":row.school_id,"sheetId":row.sheet_id,
            "studentId":row.entry.student_id,"status":row.entry.status,"justificationStatus":row.justification_status,
            "createdBy":row.created_by,"createdAt":row.created_at.to_rfc3339_opts(chrono::SecondsFormat::Millis,true),
            "updatedAt":row.updated_at.to_rfc3339_opts(chrono::SecondsFormat::Millis,true)});
        if let Some(notes) = row.entry.notes {
            item["notes"] = json!(notes);
        }
        item.as_object_mut().ok_or(Error::Storage)?.extend(
            render(row.review)?
                .as_object()
                .ok_or(Error::Storage)?
                .clone(),
        );
        output.push(item);
    }
    Ok(Value::Array(output))
}

pub fn sheets(repo: &impl Families, session: &Session, input: Value) -> Result<Value> {
    let q: Sheets = body(input)?;
    render(edaya_school::services::people::family::sheets(
        repo,
        &session.actor,
        &q.id.ids,
        q.paging.page()?,
    )?)
}

pub fn choices(c: Choices, guardian: &ActorId) -> Value {
    let children=c.children.iter().map(|child|json!({
        "id":child.id,"schoolId":child.school_id,"firstName":child.first_name,
        "lastName":child.last_name,"status":child.status,"identifier":child.identifier,"photoUrl":child.photo_url
    })).collect::<Vec<_>>();
    let enrollments=c.enrollments.iter().map(|(e,name)|json!({
        "studentId":e.student_id,"academicYearId":e.academic_year_id,"classGroupId":e.class_group_id,
        "status":if e.active(){"active"}else{"closed"},"enrollmentIndex":e.enrollment_index,"classLabel":name
    })).collect::<Vec<_>>();
    let years = c
        .years
        .iter()
        .map(|y| {
            json!({"id":y.id,"schoolId":y.school_id,"name":y.name,"status":y.status,
       "startDate":y.start_date.to_rfc3339_opts(chrono::SecondsFormat::Millis,true),
       "endDate":y.end_date.to_rfc3339_opts(chrono::SecondsFormat::Millis,true)})
        })
        .collect::<Vec<_>>();
    json!({"guardianId":guardian,"school":{"id":c.school.id,"name":c.school.name,"timeZone":c.school.time_zone},
        "children":children,"years":years,"enrollments":enrollments})
}
