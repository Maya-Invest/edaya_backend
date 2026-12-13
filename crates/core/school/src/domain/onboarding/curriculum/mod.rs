use super::*;
use crate::domain::academics::academic;
use crate::domain::academics::teaching::{ClassSubject, Subject, Workload};

macro_rules! spec {
 ($name:ident { $($field:ident:$ty:ty),* $(,)? }) => {
    #[derive(Deserialize,Serialize,Clone)]
    #[serde(rename_all="camelCase",deny_unknown_fields)]
    pub struct $name { $(pub $field:$ty,)* }
 };
}
spec!(Selection{templates:Vec<String>,levels:Vec<LevelChoice>});
spec!(LevelChoice{grade_level_id:String,class_count:u32,capacity:u32,class_naming_mode:Option<String>});
spec!(Dataset{id:String,version:String,schema_version:u8,country_code:String,disciplines:Vec<Entry>,subject_categories:Vec<Entry>,grade_scales:Vec<Scale>,calendar_profiles:Vec<Calendar>,templates:Vec<Template>});
spec!(Entry {
    code: String,
    name: String
});
spec!(Calendar{code:String,period_type:String,periods:Vec<Term>});
spec!(Term {
    code: String,
    name: String,
    weight: f64
});
spec!(Template{id:String,label:String,description:String,cycle:String,calendar_profile_code:String,report_presentation:Presentation,grade_levels:Vec<Level>});
spec!(Presentation {
    include_summary: bool,
    include_comments: bool
});
spec!(Level{id:String,code:String,name:String,short_label:String,order:u32,exam_year:Option<bool>,exam_name:Option<String>,subjects:Vec<Course>,report_modules:Vec<Module>,grading_policy:Policy});
spec!(Policy {
    grade_scale_code: String,
    pass_threshold: f64
});
spec!(Course{code:String,name:String,short_name:String,discipline_code:String,category_code:String,coefficient:f64,is_optional:bool,chapters:Vec<Chapter>,report_module_code:Option<String>,report_order:u32});
spec!(Chapter {
    code: String,
    title: String,
    order: u32
});
spec!(Module{code:String,name:String,order:u32,weighting_mode:String,explicit_weight:Option<f64>});
spec!(Scale{code:String,name:String,min_score:f64,max_score:f64,decimal_places:u8,rounding_mode:String,interval_convention:String,ranges:Vec<Range>});
spec!(Range {
    code: String,
    min_score: f64,
    max_score: f64,
    label: String
});
spec!(Counts {
    grade_level_count: usize,
    class_group_count: usize,
    subject_count: usize,
    class_subject_count: usize,
    grade_scale_count: usize,
    report_module_count: usize,
    report_subject_assignment_count: usize
});

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CatalogItem {
    pub id: String,
    pub school_id: SchoolId,
    pub short_name: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_active: Option<bool>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub updated_at: Option<Instant>,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ReportModule {
    pub id: String,
    pub school_id: SchoolId,
    pub grade_level_id: GradeId,
    pub academic_year_id: YearId,
    pub name: String,
    pub short_name: String,
    pub order: u32,
    pub weighting_mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explicit_weight: Option<f64>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}
use crate::domain::school_life::logbook::{ChapterLink, Matter};
#[derive(Default)]
pub struct Structure {
    pub disciplines: Vec<CatalogItem>,
    pub categories: Vec<CatalogItem>,
    pub grades: Vec<Grade>,
    pub classes: Vec<Class>,
    pub subjects: Vec<Subject>,
    pub offerings: Vec<ClassSubject>,
    pub scales: Vec<GradeScale>,
    pub modules: Vec<ReportModule>,
    pub matters: Vec<Matter>,
    pub progress: Vec<ChapterLink>,
}
impl Structure {
    pub fn counts(&self) -> Counts {
        Counts {
            grade_level_count: self.grades.len(),
            class_group_count: self.classes.len(),
            subject_count: self.subjects.len(),
            class_subject_count: self.offerings.len(),
            grade_scale_count: self.scales.len(),
            report_module_count: self.modules.len(),
            report_subject_assignment_count: self
                .subjects
                .iter()
                .filter(|s| s.report_module_id.is_some())
                .count(),
        }
    }
}
type Chosen<'a> = (&'a Template, &'a Level, &'a LevelChoice);
fn distinct<T: std::hash::Hash + Eq>(mut keys: impl Iterator<Item = T>) -> bool {
    let mut seen = HashSet::new();
    keys.all(|k| seen.insert(k))
}
fn invalid() -> Error {
    Error::Invalid("Invalid onboarding dataset")
}

mod selection;
mod structure;
