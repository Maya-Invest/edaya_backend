use super::*;

pub fn round(value: f64, scale: Option<&GradeScale>) -> f64 {
    let factor = 10_f64.powi(i32::from(scale.and_then(|s| s.decimal_places).unwrap_or(2)));
    let scaled = value * factor;
    let corrected = scaled + f64::EPSILON * scaled.abs().max(1.0) * 4.0;
    let result = if scale.and_then(|s| s.rounding_mode.as_deref()) == Some("truncate") {
        corrected.trunc()
    } else {
        corrected.round()
    };
    result / factor
}
impl Calculation {
    pub fn describe(value: f64, policy: &GradingPolicy) -> Result<Self> {
        let scale = &policy.scale;
        let reported_value = round(value, Some(scale));
        let range = scale
            .ranges
            .iter()
            .enumerate()
            .find(|(i, r)| {
                reported_value >= r.min_score
                    && (reported_value < r.max_score
                        || (reported_value == r.max_score
                            && (scale.interval_convention.as_deref() == Some("legacy-closed")
                                || *i + 1 == scale.ranges.len())))
            })
            .map(|(_, r)| r)
            .ok_or(Error::Storage)?;
        Ok(Self {
            value,
            reported_value,
            policy_revision: policy.revision,
            scale_id: scale.id.clone(),
            scale_revision: scale.revision.unwrap_or_default(),
            decimal_places: scale.decimal_places.unwrap_or(2),
            rounding_mode: scale
                .rounding_mode
                .clone()
                .unwrap_or_else(|| "nearest".into()),
            maximum: scale.max_score,
            mention: Mention {
                id: range.id.clone().ok_or(Error::Storage)?,
                code: range.letter.clone(),
                label: range
                    .interpretation
                    .clone()
                    .unwrap_or_else(|| range.letter.clone()),
            },
        })
    }
}
pub fn competition(mut values: Vec<(String, f64)>) -> BTreeMap<String, (usize, usize)> {
    values.sort_by(|a, b| b.1.total_cmp(&a.1));
    let count = values.len();
    let mut rank = 0;
    let mut previous = None;
    values
        .into_iter()
        .enumerate()
        .map(|(i, (id, v))| {
            if previous != Some(v) {
                rank = i + 1;
                previous = Some(v)
            }
            (id, (rank, count))
        })
        .collect()
}
pub fn rankings(sheet: &Sheet, rows: &[Mark]) -> BTreeMap<String, (usize, usize)> {
    rank_rows(sheet, rows.iter())
}

// Group references in storage order. The caller still chooses the sheet order.
pub(crate) struct MarksBySheet<'a>(BTreeMap<&'a str, Vec<&'a Mark>>);

impl<'a> MarksBySheet<'a> {
    pub(crate) fn new(rows: &'a [Mark]) -> Self {
        let mut sheets = BTreeMap::new();
        for row in rows {
            #[cfg(feature = "query-cost")]
            profile::join();
            sheets
                .entry(row.assessment_id.as_str())
                .or_insert_with(Vec::new)
                .push(row);
        }
        Self(sheets)
    }

    fn rows(&self, sheet: &Sheet) -> impl Iterator<Item = &'a Mark> {
        self.0.get(sheet.id.as_str()).into_iter().flatten().copied()
    }

    pub(crate) fn mark(&self, sheet: &Sheet, student: &StudentId) -> Option<&'a Mark> {
        self.rows(sheet).find(|row| {
            #[cfg(feature = "query-cost")]
            profile::join();
            row.student_id == *student
        })
    }

    pub(crate) fn rankings(&self, sheet: &Sheet) -> BTreeMap<String, (usize, usize)> {
        rank_rows(sheet, self.rows(sheet))
    }
}

fn rank_rows<'a>(
    sheet: &Sheet,
    rows: impl Iterator<Item = &'a Mark>,
) -> BTreeMap<String, (usize, usize)> {
    let mut groups = BTreeMap::new();
    if sheet.marks_status != Stage::Submitted {
        return BTreeMap::new();
    }
    let roster = sheet
        .marks_review
        .roster_student_ids
        .iter()
        .collect::<HashSet<_>>();
    for row in rows {
        #[cfg(feature = "query-cost")]
        profile::rank();
        if row.assessment_id != sheet.id
            || !roster.contains(&row.student_id)
            || matches!(
                row.designation,
                Some(Designation::Absent | Designation::Exempt)
            )
        {
            continue;
        }
        let Some(score) = row.score else { continue };
        let key = row
            .calculation
            .as_ref()
            .map(|c| (&c.scale_id, c.scale_revision, c.policy_revision));
        let value = row
            .calculation
            .as_ref()
            .map_or_else(|| round(score, None), |c| c.reported_value);
        groups
            .entry(key)
            .or_insert_with(Vec::new)
            .push((row.id.clone(), value));
    }
    groups.into_values().flat_map(competition).collect()
}
pub fn average(rows: &[(&Sheet, &Mark)], policy: Option<&GradingPolicy>) -> Option<f64> {
    if policy.is_some_and(|p| p.status.as_deref() != Some("completed")) {
        return None;
    }
    let mut weight = 0.0;
    let mut total = 0.0;
    for &(sheet, mark) in rows {
        if let Some(p) = policy
            && mark
                .calculation
                .as_ref()
                .is_some_and(|c| c.policy_revision != p.revision)
        {
            return None;
        }
        if sheet.marks_status != Stage::Submitted
            || matches!(
                mark.designation,
                Some(Designation::Absent | Designation::Exempt)
            )
        {
            continue;
        }
        let Some(score) = mark.score else { continue };
        let normalized = if let Some(p) = policy {
            mark.original_entry
                .as_ref()
                .map_or(score / sheet.max_score, |e| e.value / e.maximum)
                * p.scale.max_score
        } else {
            score / sheet.max_score * 20.0
        };
        total += normalized * sheet.coefficient;
        weight += sheet.coefficient;
    }
    (weight > 0.0).then(|| total / weight)
}
