use super::*;
use catalog::Period;

pub struct PeriodResults {
    pub class: Class,
    pub period: Period,
    pub report: Option<Report>,
    pub ready: bool,
    pub average: Option<f64>,
    pub grading: Option<Calculation>,
    pub sections: Vec<Section>,
    pub marks: Vec<Contribution>,
}

pub struct MarkPage<'a> {
    pub section: Option<&'a Section>,
    pub items: Vec<&'a Contribution>,
    pub focus: Option<&'a Contribution>,
    pub more: bool,
}
impl PeriodResults {
    pub fn publication(&self) -> &'static str {
        if self.report.is_some() {
            "published"
        } else {
            "provisional"
        }
    }
    pub(crate) fn select_subject(&mut self, subject: &str) {
        let section = Section::lookup(&self.sections, subject);
        self.marks.retain(|row| {
            section.is_some_and(|s| {
                s.subject_id.as_ref() == Some(&row.subject)
                    || s.class_subject_id.as_ref() == Some(&row.sheet.class_subject_id)
            })
        });
        self.marks
            .sort_by(|a, b| b.date().cmp(&a.date()).then(a.mark.id.cmp(&b.mark.id)));
    }

    pub fn mark_page(
        &self,
        q: &SubjectQuery,
        cursor: Option<(Option<Instant>, String)>,
        limit: usize,
    ) -> Result<MarkPage<'_>> {
        if !(1..=100).contains(&limit) {
            return Err(Error::Invalid("Invalid limit"));
        }
        let mut items = self
            .marks
            .iter()
            .filter(|row| {
                cursor.as_ref().is_none_or(|(date, id)| {
                    row.date() < *date || row.date() == *date && row.mark.id > *id
                })
            })
            .take(limit + 1)
            .collect::<Vec<_>>();
        let more = items.len() > limit;
        items.truncate(limit);
        let focus = q
            .focus_mark_id
            .as_ref()
            .filter(|id| !items.iter().any(|row| row.mark.id == **id))
            .and_then(|id| self.marks.iter().find(|row| row.mark.id == *id));
        Ok(MarkPage {
            section: Section::lookup(&self.sections, &q.subject_id),
            items,
            focus,
            more,
        })
    }
}
