use super::*;

impl ImportKind {
    pub fn name(self) -> &'static str {
        use ImportKind::*;
        match self {
            AcademicDisciplines => "academicDisciplines",
            PlacementStatuses => "placementStatuses",
            Classes => "classGroups",
            Subjects => "subjects",
            Students => "students",
            Guardians => "guardians",
            Teachers => "teachers",
            Staff => "staffMembers",
            GuardianRelationships => "guardianLinks",
            ClassOfferings => "classSubjects",
            TeacherAssignments => "teacherAssignments",
            Chapters => "subjectMatters",
            Billing => "studentServiceEnrollments",
            Payments => "payments",
        }
    }
    pub fn template(self) -> &'static Template {
        static DEFINITIONS: OnceLock<HashMap<ImportKind, Template>> = OnceLock::new();
        &DEFINITIONS.get_or_init(|| {
            serde_json::from_str(include_str!(
                "../../../../../../data/catalogs/import-templates.json"
            ))
            .expect("pinned import catalog")
        })[&self]
    }
    pub fn human(self) -> bool {
        matches!(
            self,
            Self::Students | Self::Teachers | Self::Guardians | Self::Staff
        )
    }
    pub fn named(self) -> bool {
        matches!(
            self,
            Self::AcademicDisciplines
                | Self::PlacementStatuses
                | Self::Classes
                | Self::Subjects
                | Self::Chapters
        )
    }
    pub fn business_key(self) -> &'static [&'static str] {
        use ImportKind::*;
        match self {
            Students | Teachers | Guardians | Staff => &["identifier"],
            GuardianRelationships => &["guardianId", "studentId"],
            ClassOfferings => &["classGroupId", "subjectId"],
            TeacherAssignments => &["teacherId", "kind", "classGroupId", "subjectId"],
            Billing => &["studentId", "catalogServiceId"],
            Payments => &["reference"],
            _ => &[],
        }
    }
}
