use super::*;

pub struct Source {
    pub version: String,
    pub student: Option<Student>,
    pub class: Option<Class>,
    pub year: AcademicYear,
    pub facts: Facts,
}
pub(super) fn student_name(v: &Student) -> String {
    format!("{} {}", v.first_name, v.last_name)
}
pub(super) fn school_year(repo: &impl Documents, id: &YearId) -> Result<AcademicYear> {
    repo.school_years()?
        .into_iter()
        .find(|y| y.id == *id)
        .ok_or_else(missing)
}
pub(super) fn assets(
    repo: &impl Documents,
    s: &School,
    student: Option<&Student>,
    key: &str,
) -> Result<Assets> {
    let mut map = Assets::new();
    for (field, id, owner, purpose) in [
        (
            "logoUrl",
            &s.logo_attachment_id,
            s.id.as_str(),
            "school.logo",
        ),
        (
            "crestUrl",
            &s.crest_attachment_id,
            s.id.as_str(),
            "school.crest",
        ),
        (
            "stampUrl",
            &s.stamp_attachment_id,
            s.id.as_str(),
            "school.stamp",
        ),
        (
            "signatureUrl",
            &s.signature_attachment_id,
            s.id.as_str(),
            "school.signature",
        ),
        (
            "photoUrl",
            &student.and_then(|v| v.photo_attachment_id.clone()),
            student.map_or("", |v| v.id.as_str()),
            "student.portrait",
        ),
    ] {
        if let Some(id) = id
            && let Some(a) = repo.attachment(id)?
            && a.school_id == s.id
            && a.owner_id == owner
            && a.purpose == purpose
            && a.status == "ready"
        {
            map.insert(field.into(), a);
        }
    }
    if key == "student-id-card.v1" && !map.contains_key("photoUrl") {
        return Err(conflict("DOCUMENT_ASSET_MISSING", "A portrait is required"));
    }
    Ok(map)
}
