use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub section_id: String,
    pub section_kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_id: Option<AcademicSubjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coefficient: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weighting_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explicit_weight: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contributing_coefficient_sum: Option<f64>,
    #[serde(default)]
    pub order: u32,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grading: Option<Calculation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub average: Option<f64>,
    pub weight: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_section_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_subject_id: Option<OfferingId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub participant_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rank: Option<usize>,
    #[serde(default)]
    pub sub_results: Vec<Section>,
}
pub struct Contribution {
    pub sheet: Sheet,
    pub mark: Mark,
    pub subject: AcademicSubjectId,
    pub rank: Option<(usize, usize)>,
}
impl Contribution {
    pub fn date(&self) -> Option<Instant> {
        self.sheet.starts_at.or(self.sheet.due_at)
    }
}
impl Section {
    pub fn lookup<'a>(sections: &'a [Section], id: &str) -> Option<&'a Section> {
        for section in sections {
            if section.section_kind == "subject"
                && (section
                    .subject_id
                    .as_ref()
                    .is_some_and(|s| s.as_str() == id)
                    || section
                        .class_subject_id
                        .as_ref()
                        .is_some_and(|s| s.as_str() == id))
            {
                return Some(section);
            }
            if let Some(s) = Self::lookup(&section.sub_results, id) {
                return Some(s);
            }
        }
        None
    }
    pub fn subject(
        subject: &Subject,
        offer: OfferingId,
        policy: Option<&GradingPolicy>,
        value: Option<f64>,
    ) -> Result<Self> {
        let module_id = subject.report_module_id.clone();
        let grading = value
            .zip(policy)
            .map(|(v, p)| Calculation::describe(v, p))
            .transpose()?;
        let coefficient = subject.workload.coefficient;
        Ok(Self {
            section_id: format!("subject:{}", subject.id),
            section_kind: "subject".into(),
            subject_id: Some(subject.id.clone()),
            parent_section_id: policy
                .and_then(|_| module_id.as_ref().map(|id| format!("module:{id}"))),
            module_id,
            coefficient,
            weighting_mode: None,
            explicit_weight: None,
            contributing_coefficient_sum: None,
            order: if policy.is_some() {
                subject.report_order
            } else {
                0
            },
            name: subject.name.clone(),
            average: grading.as_ref().map(|c| c.reported_value),
            weight: grading.as_ref().and(coefficient).unwrap_or(0.0),
            grading,
            class_subject_id: Some(offer),
            comment: None,
            participant_count: None,
            rank: None,
            sub_results: vec![],
        })
    }
    pub fn weighted(rows: &[Self]) -> (f64, Option<f64>) {
        let weight = rows.iter().map(|s| s.weight).sum::<f64>();
        let value = (weight > 0.).then(|| {
            rows.iter()
                .filter_map(|s| s.grading.as_ref().map(|g| g.value * s.weight))
                .sum::<f64>()
                / weight
        });
        (weight, value)
    }
    pub fn group(
        modules: &[ReportModule],
        leaves: Vec<Self>,
        policy: Option<&GradingPolicy>,
    ) -> Result<Vec<Self>> {
        if policy.is_some()
            && leaves.iter().any(|s| {
                s.module_id
                    .as_ref()
                    .is_some_and(|id| !modules.iter().any(|m| m.id == *id))
            })
        {
            return Err(assessments::conflict(
                "REPORT_MODULE_SCOPE_INVALID",
                "Every assigned module must belong to the report level and year",
            ));
        }
        let mut out = vec![];
        for m in modules {
            let sub_results = leaves
                .iter()
                .filter(|s| s.module_id.as_ref() == Some(&m.id))
                .cloned()
                .collect::<Vec<_>>();
            if sub_results.is_empty() {
                continue;
            }
            let (sum, value) = Self::weighted(&sub_results);
            let grading = value
                .zip(policy)
                .map(|(v, p)| Calculation::describe(v, p))
                .transpose()?;
            let weight = if grading.is_none() {
                0.0
            } else if m.weighting_mode == "explicit" {
                m.explicit_weight.ok_or(Error::Storage)?
            } else {
                sum
            };
            out.push(Self {
                section_id: format!("module:{}", m.id),
                section_kind: "module".into(),
                module_id: Some(m.id.clone()),
                subject_id: None,
                coefficient: None,
                weighting_mode: policy.map(|_| m.weighting_mode.clone()),
                explicit_weight: policy.and(m.explicit_weight),
                contributing_coefficient_sum: policy.map(|_| sum),
                order: if policy.is_some() { m.order } else { 0 },
                name: m.name.clone(),
                average: grading.as_ref().map(|c| c.reported_value),
                grading,
                weight,
                parent_section_id: None,
                class_subject_id: None,
                comment: None,
                participant_count: None,
                rank: None,
                sub_results,
            });
        }
        out.extend(leaves.into_iter().filter(|s| s.module_id.is_none()));
        Ok(out)
    }
}
impl Section {
    pub fn flat(sections: &[Section]) -> Vec<&Section> {
        let mut out = vec![];
        for s in sections {
            out.push(s);
            out.extend(Self::flat(&s.sub_results))
        }
        out
    }
    pub fn visit(sections: &mut [Section], apply: &mut impl FnMut(&mut Section)) {
        for s in sections {
            apply(s);
            Self::visit(&mut s.sub_results, apply)
        }
    }
    pub fn preserve(sections: &mut [Section], prior: &Report, revision: u32) -> Result<()> {
        let mut comments = Self::flat(&prior.section_results)
            .into_iter()
            .filter(|s| s.comment.is_some())
            .map(|s| (s.section_id.clone(), s))
            .collect::<HashMap<_, _>>();
        Self::visit(sections, &mut |s| {
            if let Some(old) = comments.get(&s.section_id)
                && old.section_kind == s.section_kind
                && old.class_subject_id == s.class_subject_id
            {
                s.comment = old.comment.clone();
                comments.remove(&s.section_id);
            }
        });
        if comments
            .values()
            .any(|s| s.section_kind != "module" || prior.report_configuration_revision == revision)
        {
            return Err(conflict(
                "REPORT_CARD_COMMENT_REMAP_REQUIRED",
                "Clear or reconcile comments whose section identity changed before regenerating",
            ));
        }
        Ok(())
    }
}
