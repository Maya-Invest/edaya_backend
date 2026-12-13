use super::*;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum ScaleAction {
    Metadata,
    Interval,
    RemoveInterval,
    Convert,
    Delete,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ModuleAction {
    Save,
    Delete,
    Reorder,
    Assign,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Metadata {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    pub min_score: f64,
    pub max_score: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimal_places: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rounding_mode: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub description: Option<Option<String>>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Interval {
    pub id: String,
    pub letter: String,
    pub min_score: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interpretation: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScaleEdit {
    pub request_id: String,
    pub id: String,
    pub expected_revision: u32,
    pub action: ScaleAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Metadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval: Option<Interval>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval_id: Option<String>,
}
fn representable(score: f64, precision: u8) -> bool {
    let value = score * 10f64.powi(precision.into());
    value.is_finite() && (value - value.round()).abs() <= 4. * f64::EPSILON * value.abs().max(1.)
}
impl GradeScale {
    pub fn same_rules(&self, other: &Self) -> bool {
        self.id == other.id
            && self.min_score == other.min_score
            && self.max_score == other.max_score
            && self.decimal_places == other.decimal_places
            && self.rounding_mode == other.rounding_mode
            && self.ranges == other.ranges
    }
    fn thresholds(&mut self) -> Result<()> {
        let error =
            Error::Invalid("Intervals must cover the grading scale without gaps or overlaps");
        let precision = self.decimal_places.unwrap_or(1);
        if precision > 3
            || self.min_score < 0.
            || !matches!(self.rounding_mode.as_deref(), Some("nearest" | "truncate"))
        {
            return Err(Error::Invalid("Invalid grading scale"));
        }
        if self.min_score >= self.max_score {
            return Err(conflict(
                "INVALID_SCALE_BOUNDS",
                "Scale minimum must be less than its maximum",
            ));
        }
        if self.interval_convention.as_deref() != Some("continuous") {
            if self
                .ranges
                .iter()
                .any(|r| r.min_score < self.min_score || r.max_score > self.max_score)
            {
                return Err(error);
            }
            return Ok(());
        }
        if !representable(self.min_score, precision) || !representable(self.max_score, precision) {
            return Err(Error::Invalid(
                "Scale precision does not support these bounds",
            ));
        }
        self.ranges
            .sort_by(|a, b| a.min_score.total_cmp(&b.min_score));
        let mut ids = HashSet::new();
        let mut labels = HashSet::new();
        let mut next = self.max_score;
        for r in self.ranges.iter_mut().rev() {
            if r.min_score >= next
                || !ids.insert(required(r.id.as_deref().unwrap_or_default())?)
                || !labels.insert(r.letter.clone())
                || r.interpretation
                    .as_ref()
                    .is_none_or(|s| s.trim().is_empty())
            {
                return Err(error);
            }
            r.max_score = next;
            next = r.min_score;
        }
        if !self.ranges.is_empty() && next != self.min_score {
            return Err(error);
        }
        Ok(())
    }
    pub fn check_threshold(&self, score: f64) -> Result<()> {
        if score < self.min_score
            || score > self.max_score
            || !representable(score, self.decimal_places.unwrap_or(1))
        {
            return Err(conflict(
                "INVALID_REPORT_PASS_THRESHOLD",
                "Passing threshold must match the grading scale bounds and precision",
            ));
        }
        Ok(())
    }
}
impl ScaleEdit {
    pub fn apply(
        &self,
        school: &SchoolId,
        previous: Option<GradeScale>,
        used: bool,
        now: Instant,
        generate: impl Fn() -> String,
    ) -> Result<GradeScale> {
        let revision = previous.as_ref().and_then(|s| s.revision).unwrap_or(0);
        if self.expected_revision != revision {
            return Err(conflict(
                "GRADE_SCALE_REVISION_CONFLICT",
                "Reload the scale before saving",
            ));
        }
        let exists = previous.is_some();
        if !exists && (self.action != ScaleAction::Metadata || self.metadata.is_none()) {
            return Err(conflict("GRADE_SCALE_REQUIRED", "Create the scale first"));
        }
        let mut s = previous.unwrap_or(GradeScale {
            id: required(&self.id)?,
            school_id: school.clone(),
            name: String::new(),
            short_name: None,
            min_score: 0.,
            max_score: 0.,
            decimal_places: Some(1),
            rounding_mode: Some("nearest".into()),
            interval_convention: Some("continuous".into()),
            revision: Some(0),
            description: None,
            is_default: Some(false),
            created_at: Some(now),
            ranges: vec![],
        });
        let protected = used || s.is_default == Some(true);
        if self.action == ScaleAction::Delete {
            if protected {
                return Err(conflict(
                    "GRADE_SCALE_IN_USE",
                    "A default or referenced scale cannot be deleted",
                ));
            }
            return Ok(s);
        }
        if self.action == ScaleAction::Metadata {
            let data = self
                .metadata
                .as_ref()
                .ok_or_else(|| conflict("SCALE_METADATA_REQUIRED", "Scale details are required"))?;
            s.name = required(&data.name)?;
            s.short_name = Some(academic::short_name(
                &s.name,
                data.short_name.as_deref().or(s.short_name.as_deref()),
            )?);
            s.min_score = data.min_score;
            s.max_score = data.max_score;
            s.decimal_places = Some(data.decimal_places.unwrap_or(1));
            s.rounding_mode = Some(
                data.rounding_mode
                    .clone()
                    .unwrap_or_else(|| "nearest".into()),
            );
            if let Some(description) = &data.description {
                s.description = description.as_deref().map(required).transpose()?
            }
        } else if self.action == ScaleAction::Convert {
            s.interval_convention = Some("continuous".into());
            for r in &mut s.ranges {
                r.id.get_or_insert_with(&generate);
                r.interpretation.get_or_insert_with(|| r.letter.clone());
            }
        } else if s.interval_convention.as_deref() != Some("continuous") {
            return Err(conflict(
                "GRADE_SCALE_CONVERSION_REQUIRED",
                "Convert legacy intervals explicitly before editing thresholds",
            ));
        } else if self.action == ScaleAction::Interval {
            let r = self
                .interval
                .as_ref()
                .ok_or_else(|| conflict("INTERVAL_REQUIRED", "An interval is required"))?;
            let id = required(&r.id)?;
            s.ranges.retain(|i| i.id.as_ref() != Some(&id));
            s.ranges.push(ScoreRange {
                id: Some(id),
                letter: required(&r.letter)?,
                min_score: r.min_score,
                max_score: s.max_score,
                interpretation: r.interpretation.as_deref().map(required).transpose()?,
            })
        } else {
            let index = s
                .ranges
                .iter()
                .position(|r| r.id.is_some() && r.id == self.interval_id)
                .ok_or_else(|| conflict("INTERVAL_REQUIRED", "Choose an existing interval"))?;
            if index == 0 && s.ranges.len() > 1 {
                return Err(conflict(
                    "BASE_INTERVAL_REQUIRED",
                    "The lowest interval must remain anchored to the scale minimum",
                ));
            }
            s.ranges.remove(index);
        }
        if s.ranges.is_empty() && protected {
            return Err(conflict(
                "GRADE_SCALE_INCOMPLETE",
                "A used or default scale must remain complete",
            ));
        }
        s.thresholds()?;
        if exists {
            s.revision = Some(revision.checked_add(1).ok_or(Error::Storage)?)
        }
        Ok(s)
    }
}
