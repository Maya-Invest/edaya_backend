use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Titles {
    pub fr: String,
    pub en: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub template_key: String,
    pub template_version: String,
    pub locales: Vec<String>,
    pub format: String,
    pub source_type: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub numbering_kind: Option<String>,
    pub teacher_operational: bool,
    pub family_download: bool,
    pub titles: Titles,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Fields {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recipient: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub request_id: String,
    pub template_key: String,
    pub source_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_year_id: Option<YearId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_period_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_subject_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub student_id: Option<StudentId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_id: Option<ClassId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teacher_id: Option<ActorId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub staff_fields: Option<Fields>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issuance_id: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Query {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub student_id: Option<StudentId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_year_id: Option<YearId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_id: Option<ClassId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Manage {
    pub request_id: String,
    pub issuance_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}
impl Query {
    pub fn includes(&self, r: &Projection) -> bool {
        self.student_id
            .as_ref()
            .is_none_or(|id| Some(id) == r.student_id.as_ref())
            && self
                .academic_year_id
                .as_ref()
                .is_none_or(|id| id == &r.academic_year_id)
            && self
                .class_group_id
                .as_ref()
                .is_none_or(|id| Some(id) == r.class_group_id.as_ref())
            && self
                .template_key
                .as_ref()
                .is_none_or(|id| id == &r.template_key)
            && self.source_id.as_ref().is_none_or(|id| id == &r.source_id)
            && self.status.as_ref().is_none_or(|id| id == &r.status)
    }
}
impl Template {
    pub fn visible(&self, kind: Kind) -> bool {
        match kind {
            Kind::Teacher => self.teacher_operational,
            Kind::Guardian | Kind::Student => self.family_download,
            Kind::Staff => true,
        }
    }
    pub fn title(&self, locale: &str) -> Result<String> {
        match locale {
            "fr" => Ok(self.titles.fr.clone()),
            "en" => Ok(self.titles.en.clone()),
            _ => Err(Error::Invalid("Unknown document language")),
        }
    }
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub subjects: Vec<Label>,
    pub grades: Vec<Label>,
    pub matters: Vec<Label>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Label {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub fr: String,
    pub en: String,
}

impl Label {
    fn text(&self, en: bool) -> &str {
        if en { &self.en } else { &self.fr }
    }
    fn matches(&self, v: &str) -> bool {
        self.fr == v || self.en == v
    }
}
impl Catalog {
    pub fn subject(&self, name: &str, code: Option<&str>, en: bool) -> String {
        let v = name.trim();
        let label = code
            .and_then(|c| self.subjects.iter().find(|s| s.code.as_deref() == Some(c)))
            .or_else(|| self.subjects.iter().rev().find(|s| s.fr == v))
            .or_else(|| self.subjects.iter().rev().find(|s| s.en == v));
        label
            .filter(|l| l.matches(v))
            .map_or(name, |l| l.text(en))
            .into()
    }
    pub fn class(&self, name: &str, en: bool) -> String {
        for l in &self.grades {
            for prefix in [&l.fr, &l.en] {
                if let Some(rest) = name.trim().strip_prefix(prefix)
                    && (rest.is_empty() || rest.starts_with(' '))
                {
                    return format!("{}{rest}", l.text(en));
                }
            }
        }
        name.into()
    }
    pub fn chapter(&self, name: &str, en: bool) -> String {
        self.matters
            .iter()
            .rev()
            .find(|l| l.matches(name.trim()))
            .map_or(name, |l| l.text(en))
            .into()
    }
    pub fn period(name: &str, en: bool) -> String {
        let mut words = name.split_whitespace();
        if let (Some(label), Some(n), None) = (words.next(), words.next(), words.next())
            && n.bytes().all(|c| c.is_ascii_digit())
        {
            for (fr, english) in [("Trimestre", "Term"), ("Semestre", "Semester")] {
                if label.eq_ignore_ascii_case(fr) || label.eq_ignore_ascii_case(english) {
                    return format!("{} {n}", if en { english } else { fr });
                }
            }
        }
        name.into()
    }
}
