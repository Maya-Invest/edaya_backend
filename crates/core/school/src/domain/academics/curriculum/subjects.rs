use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubjectInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<AcademicSubjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_id: Option<AcademicSubjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grade_level_id: Option<GradeId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_year_id: Option<YearId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub report_module_id: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_order: Option<u32>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub coefficient: Option<Option<f64>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub periods_per_week: Option<Option<u32>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub min_period_span: Option<Option<u32>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub max_period_span: Option<Option<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_optional: Option<bool>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub discipline_id: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_report_configuration_revision: Option<u32>,
    #[serde(default)]
    pub class_subject_ids_by_class_group_id: IdMap,
    #[serde(default)]
    pub expected_participation_revisions: RevisionMap,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubjectHours {
    pub class_subject_id: OfferingId,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub periods_per_week: Option<Option<u32>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub min_period_span: Option<Option<u32>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub max_period_span: Option<Option<u32>>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Offer {
    pub class_subject_id: OfferingId,
    pub is_offered: bool,
    pub expected_participation_revision: u32,
}
impl Workload {
    pub fn check(&self) -> Result<()> {
        if self.coefficient.is_some_and(|c| !c.is_finite() || c <= 0.)
            || [
                self.periods_per_week,
                self.min_period_span,
                self.max_period_span,
            ]
            .contains(&Some(0))
        {
            return Err(Error::Invalid("Expected a positive workload"));
        }
        if let (Some(a), Some(b)) = (self.min_period_span, self.max_period_span)
            && a > b
        {
            return Err(Error::Conflict(
                "CLASS_SUBJECT_PERIOD_SPAN_INVALID",
                "maxPeriodSpan must be greater than or equal to minPeriodSpan".into(),
            ));
        }
        Ok(())
    }
}
impl SubjectHours {
    pub fn update(self, v: &mut Workload) -> Result<()> {
        if let Some(h) = self.periods_per_week {
            v.periods_per_week = h
        }
        if let Some(h) = self.min_period_span {
            v.min_period_span = h
        }
        if let Some(h) = self.max_period_span {
            v.max_period_span = h
        }
        v.check()
    }
}
impl SubjectInput {
    pub fn apply_workload(&self, v: &mut Workload) -> Result<()> {
        if let Some(h) = self.coefficient {
            v.coefficient = h
        }
        if let Some(h) = self.periods_per_week {
            v.periods_per_week = h
        }
        if let Some(h) = self.min_period_span {
            v.min_period_span = h
        }
        if let Some(h) = self.max_period_span {
            v.max_period_span = h
        }
        v.check()
    }
    pub fn prepare(
        &self,
        school: &SchoolId,
        old: Option<&Subject>,
        at: Instant,
    ) -> Result<Subject> {
        let missing = Error::Invalid("Missing subject field");
        let mut v = if let Some(s) = old {
            if s.school_id != *school
                || self
                    .academic_year_id
                    .as_ref()
                    .is_some_and(|y| y != &s.academic_year_id)
                || self
                    .grade_level_id
                    .as_ref()
                    .is_some_and(|g| g != &s.grade_level_id)
            {
                return Err(Error::Conflict(
                    "SUBJECT_PLACEMENT_IMMUTABLE",
                    "A subject cannot move between schools, grades or academic years".into(),
                ));
            }
            s.clone()
        } else {
            let label = text(self.name.as_deref().ok_or(missing.clone())?)?;
            Subject {
                id: self.id.clone().ok_or(missing.clone())?,
                school_id: school.clone(),
                grade_level_id: self.grade_level_id.clone().ok_or(missing.clone())?,
                academic_year_id: self.academic_year_id.clone().ok_or(missing.clone())?,
                short_name: name(&label, self.short_name.as_deref(), None)?,
                name: label,
                category_id: text(self.category_id.as_deref().ok_or(missing)?)?,
                discipline_id: None,
                report_module_id: None,
                report_order: 0,
                is_optional: false,
                color: "mint".into(),
                workload: Workload {
                    coefficient: None,
                    periods_per_week: None,
                    min_period_span: None,
                    max_period_span: None,
                },
                created_at: self.created_at.unwrap_or(at),
            }
        };
        if let Some(n) = &self.name {
            v.name = text(n)?
        }
        if let Some(s) = &self.short_name {
            v.short_name = name(&v.name, Some(s), None)?
        }
        if let Some(c) = &self.category_id {
            v.category_id = text(c)?
        }
        if let Some(c) = &self.color {
            if !matches!(c.as_str(), "mint" | "sky" | "warm") {
                return Err(Error::Invalid("Unknown subject color"));
            }
            v.color = c.clone()
        }
        if let Some(o) = self.report_order {
            v.report_order = o
        }
        if let Some(o) = self.is_optional {
            v.is_optional = o
        }
        if let Some(m) = &self.report_module_id {
            v.report_module_id = m.as_deref().map(text).transpose()?
        }
        if let Some(d) = &self.discipline_id {
            v.discipline_id = d.as_deref().map(text).transpose()?
        }
        self.apply_workload(&mut v.workload)?;
        Ok(v)
    }
}
impl Subject {
    pub fn mirrored(&self, class: &Class, id: OfferingId, now: Instant) -> ClassSubject {
        ClassSubject {
            id,
            subject_id: self.id.clone(),
            class_group_id: class.id.clone(),
            is_offered: !self.is_optional,
            participation_revision: 1,
            completed_percentage: 0.,
            chapter_count: 0,
            ongoing_chapter_count: 0,
            completed_chapter_count: 0,
            workload: self.workload.clone(),
            created_at: now,
        }
    }
    pub fn affects_results(&self, old: Option<&Self>) -> bool {
        old.is_none_or(|s| {
            self.name != s.name
                || self.workload.coefficient != s.workload.coefficient
                || self.report_module_id != s.report_module_id
                || self.report_order != s.report_order
        })
    }
}
impl ClassSubject {
    pub fn check_roster(&self, expected: Option<u32>) -> Result<()> {
        if expected != Some(self.participation_revision) {
            return Err(Error::Conflict(
                "SUBJECT_PARTICIPATION_REVISION_CONFLICT",
                "The subject roster changed. Reload before retrying".into(),
            ));
        }
        Ok(())
    }
    pub fn advance_roster(&mut self) -> Result<()> {
        self.participation_revision = self
            .participation_revision
            .checked_add(1)
            .ok_or(Error::Storage)?;
        Ok(())
    }
    pub fn compulsory(
        &self,
        placement: &Enrollment,
        old: Option<&Participation>,
        bounds: (Instant, Instant),
        at: Instant,
        id: impl FnOnce() -> String,
    ) -> Result<Option<Participation>> {
        let limit = bounds.1.min(placement.ended_at().unwrap_or(bounds.1));
        let annual = old.filter(|v| v.scope == SelectionScope::Annual);
        let begin = placement
            .enrolled_at
            .max(bounds.0)
            .max(annual.map_or(at, |v| v.enrolled_at));
        if limit <= begin || limit <= at || annual.is_some_and(|v| v.ended_at == Some(limit)) {
            return Ok(None);
        }
        Ok(Some(Participation {
            id: old.map_or_else(id, |v| v.id.clone()),
            student_class_enrollment_id: placement.id.clone(),
            class_subject_id: self.id.clone(),
            enrolled_at: begin,
            ended_at: Some(limit),
            source: Source::Automatic,
            scope: SelectionScope::Annual,
            periods: vec![],
            deleted_at: None,
            deleted_by: None,
            revision: if let Some(r) = old {
                r.revision.checked_add(1).ok_or(Error::Storage)?
            } else {
                0
            },
            created_at: old.map_or(at, |v| v.created_at),
        }))
    }
}
