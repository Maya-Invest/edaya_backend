use super::*;

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Draft,
    Scheduled,
    Open,
    Closed,
    Cancelled,
    Published,
    Archived,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Answer {
    Score(u8),
    Other(String),
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub order: u32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub questions: Vec<Question>,
    pub allow_comment: bool,
    pub is_default: bool,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub archived_at: Option<Instant>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Frozen {
    pub template_id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub allow_comment: bool,
    pub questions: Vec<Question>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FormEdit {
    pub request_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub description: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub questions: Option<Vec<Question>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_comment: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_default: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Campaign {
    pub id: String,
    pub title: String,
    pub status: State,
    pub academic_year_id: YearId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_period_id: Option<String>,
    pub template_id: String,
    pub class_group_ids: Vec<ClassId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub opens_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub closes_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub opened_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub closed_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub cancelled_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub published_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub archived_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub answers_purged_at: Option<Instant>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoundEdit {
    pub request_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_year_id: Option<YearId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub academic_period_id: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_ids: Option<Vec<ClassId>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub opens_at: Option<Option<Moment>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub closes_at: Option<Option<Moment>>,
}
impl Template {
    pub fn apply(&mut self, edit: FormEdit, now: Instant) -> Result<()> {
        if self.archived_at.is_some() {
            return Err(fail(INVALID, "Archived templates cannot be edited"));
        }
        self.title = clean(&edit.title.unwrap_or_else(|| self.title.clone()), 200)?;
        if let Some(v) = edit.description {
            self.description = v.map(|s| clean(&s, 1000)).transpose()?
        }
        self.allow_comment = edit.allow_comment.unwrap_or(self.allow_comment);
        self.is_default = edit.is_default.unwrap_or(self.is_default);
        if let Some(q) = edit.questions {
            self.questions = q
        }
        if !(1..=20).contains(&self.questions.len()) {
            return Err(Error::Invalid("Expected between 1 and 20 questions"));
        }
        let mut ids = HashSet::new();
        for q in &mut self.questions {
            q.id = clean(&q.id, 80)?;
            q.label = clean(&q.label, 500)?;
            if let Some(s) = &q.description {
                q.description = Some(clean(s, 1000)?)
            }
            if !ids.insert(q.id.clone()) {
                return Err(Error::Invalid("Question IDs must be unique"));
            }
        }
        self.updated_at = now;
        Ok(())
    }
    pub fn freeze(&self) -> Frozen {
        Frozen {
            template_id: self.id.clone(),
            title: self.title.clone(),
            description: self.description.clone(),
            allow_comment: self.allow_comment,
            questions: self.questions.clone(),
        }
    }
}
impl Campaign {
    pub fn editable(&self) -> bool {
        matches!(self.status, State::Draft | State::Scheduled)
    }
    pub fn window(&self) -> Result<()> {
        if self.status == State::Scheduled && (self.opens_at.is_none() || self.closes_at.is_none())
        {
            return Err(fail(INVALID, "A schedule requires opensAt and closesAt"));
        }
        if self
            .opens_at
            .zip(self.closes_at)
            .is_some_and(|(a, b)| a >= b)
        {
            return Err(fail(INVALID, "closesAt must be after opensAt"));
        }
        Ok(())
    }
    pub fn change(&mut self, to: State, at: Instant) -> Result<()> {
        use State::*;
        match (self.status, to) {
            (Draft, Scheduled) => {}
            (Draft | Scheduled, Open) => {
                if self.closes_at.is_some_and(|v| at >= v) {
                    return Err(fail(CLOSED, "The campaign cutoff has already passed"));
                }
                self.opened_at = Some(at);
                self.opens_at.get_or_insert(at);
            }
            (Open, Closed) => self.closed_at = Some(at),
            (Draft | Scheduled | Open, Cancelled) => self.cancelled_at = Some(at),
            (Closed, Published) => {
                self.raw_available()?;
                self.published_at = Some(at)
            }
            (Cancelled | Published, Archived) => self.archived_at = Some(at),
            _ => return Err(fail(INVALID, "Invalid campaign transition")),
        }
        self.status = to;
        self.updated_at = at;
        self.window()
    }
    pub fn raw_available(&self) -> Result<()> {
        if self.answers_purged_at.is_some() {
            return Err(fail(PURGED, "Raw answers have already been deleted"));
        }
        Ok(())
    }
}
