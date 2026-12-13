use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Proposal {
    pub workflow: String,
    pub target_id: String,
    pub title: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub description: Option<String>,
    pub kind: Category,
    pub student_ids: Vec<StudentId>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Edit {
    pub request_id: String,
    pub expected_version: u32,
    pub proposal: Proposal,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Follow {
    pub request_id: String,
    pub incident_id: String,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Takeover {
    pub request_id: String,
    pub incident_id: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub school_id: SchoolId,
    pub workflow: String,
    pub target_id: String,
    pub version: u32,
    pub locked: bool,
    pub payload: Payload,
    pub history: Vec<Event>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub at: Instant,
    pub subject_id: SubjectId,
    pub action: String,
    pub payload: Payload,
}

#[derive(Default, Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Payload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Box<Snapshot>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposal: Option<Proposal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcomes_need_review: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub previous: Option<Option<Decision>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<Decision>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(untagged)]
pub enum Decision {
    Incident(Box<Incident>),
    Action(Box<Applied>),
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Snapshot {
    #[serde(flatten)]
    pub incident: Incident,
    pub participants: Vec<Involvement>,
    pub actions: Vec<Applied>,
}
impl Proposal {
    pub fn clean(&mut self) -> Result<()> {
        self.target_id = required(&self.target_id)?;
        self.title = required(&self.title)?;
        if let Some(s) = &mut self.description {
            *s = s.trim().into()
        }
        if self.workflow != "discipline"
            || self.title.encode_utf16().count() > 500
            || self
                .description
                .as_ref()
                .is_some_and(|s| s.encode_utf16().count() > 20000)
            || self.student_ids.len() > 500
        {
            return Err(Error::Invalid("Invalid incident proposal"));
        }
        Ok(())
    }
}
impl State {
    pub fn initial(row: &Incident) -> Self {
        Self {
            school_id: row.school_id.clone(),
            workflow: "discipline".into(),
            target_id: row.id.clone(),
            version: 0,
            locked: false,
            payload: Payload::default(),
            history: vec![],
        }
    }
    pub fn append(
        &mut self,
        actor: &Profile,
        action: &str,
        payload: Payload,
        now: Instant,
    ) -> Result<()> {
        if action != "follow_up" {
            self.version = self.version.checked_add(1).ok_or(Error::Storage)?;
            if action == "staff_decision" {
                self.payload.outcomes_need_review = Some(false)
            } else {
                self.payload = payload.clone()
            }
            self.locked |= matches!(action, "taken_over" | "staff_decision");
        }
        self.history.push(Event {
            at: now,
            subject_id: actor.subject_id.clone(),
            action: action.into(),
            payload,
        });
        Ok(())
    }
}
impl Snapshot {
    pub fn official(&self) -> Proposal {
        let row = &self.incident;
        let mut student_ids = self
            .participants
            .iter()
            .map(|r| r.student_id.clone())
            .collect::<Vec<_>>();
        student_ids.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        Proposal {
            workflow: "discipline".into(),
            target_id: row.id.clone(),
            title: row.title.clone(),
            description: Some(row.description.clone()),
            kind: row.kind,
            student_ids,
        }
    }
    pub fn has_outcomes(&self) -> bool {
        self.incident.status != "open" || !self.actions.is_empty()
    }
}
