use super::*;
use serde::Deserialize;

/// The batch owns the template and year. Items cannot choose an issuance id
/// or correct an existing document.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Batch {
    pub request_id: String,
    pub template_key: String,
    pub academic_year_id: Option<YearId>,
    pub locale: Option<String>,
    pub items: Vec<BatchItem>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchItem {
    pub request_id: String,
    pub source_id: String,
    pub academic_period_id: Option<String>,
    pub class_subject_id: Option<String>,
    pub student_id: Option<StudentId>,
    pub class_group_id: Option<ClassId>,
    pub teacher_id: Option<ActorId>,
    pub staff_fields: Option<Fields>,
}
pub struct Issued {
    pub source_id: String,
    pub request_id: String,
    pub outcome: std::result::Result<String, &'static str>,
}

impl Batch {
    pub fn validate_header(request_id: &str, size: usize) -> Result<()> {
        if !(1..=50).contains(&size) || request_id.trim().is_empty() {
            return Err(Error::Invalid("Invalid document batch"));
        }
        Ok(())
    }
}

/// Domain denials belong to the individual row. A storage error aborts
/// the whole transaction, including receipts from successful earlier rows.
pub fn issue_batch(
    repo: &impl Documents,
    session: &Session,
    batch: Batch,
    now: Instant,
) -> Result<Vec<Issued>> {
    Batch::validate_header(&batch.request_id, batch.items.len())?;
    batch
        .items
        .into_iter()
        .map(|item| {
            let cmd = Issue {
                id: None,
                issuance_id: None,
                request_id: item.request_id.clone(),
                source_id: item.source_id.clone(),
                template_key: batch.template_key.clone(),
                academic_year_id: batch.academic_year_id.clone(),
                locale: batch.locale.clone(),
                academic_period_id: item.academic_period_id,
                class_subject_id: item.class_subject_id,
                student_id: item.student_id,
                class_group_id: item.class_group_id,
                teacher_id: item.teacher_id,
                staff_fields: item.staff_fields,
            };
            let outcome = match issue(repo, session, cmd, false, now) {
                Ok(doc) => Ok(doc.id),
                Err(Error::Storage) => return Err(Error::Storage),
                Err(Error::Conflict(code, _)) => Err(code),
                Err(_) => Err("DOCUMENT_SOURCE_INACCESSIBLE"),
            };
            Ok(Issued {
                source_id: item.source_id,
                request_id: item.request_id,
                outcome,
            })
        })
        .collect()
}
