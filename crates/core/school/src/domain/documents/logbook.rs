use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LogbookFacts {
    pub offerings: Vec<OfferingId>,
    pub payload: BookPayload,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BookPayload {
    pub school_name: String,
    pub class_label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub school_city: Option<String>,
    pub school_year: String,
    pub document_title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_to: Option<String>,
    pub subjects: Vec<BookSubject>,
    pub summary: BookCounts,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BookCounts {
    pub session_count: usize,
    pub subject_count: usize,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BookSubject {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teacher_name: Option<String>,
    pub entries: Vec<BookEntry>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BookEntry {
    pub date: String,
    pub time_label: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub homework: Option<String>,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chapters: Option<Vec<BookChapter>>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BookChapter {
    pub name: String,
    pub coverage_label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}
pub fn family_note(raw: Option<&str>) -> Option<String> {
    let v = raw?.trim();
    if !v.starts_with("{\"edayaLogbook\":") {
        return (!v.is_empty()).then(|| v.to_owned());
    }
    let data: serde_json::Value = serde_json::from_str(v).ok()?;
    let fields = &data["edayaLogbook"];
    let lines = std::iter::once(&fields["content"])
        .chain(fields["objectives"].as_array().into_iter().flatten())
        .chain(std::iter::once(&fields["homework"]))
        .filter_map(|v| v.as_str())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>();
    (!lines.is_empty()).then(|| lines.join("\n"))
}
