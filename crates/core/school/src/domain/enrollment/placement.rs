use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Promoted,
    Retained,
    Graduated,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progression {
    pub progression_decision: Decision,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub progression_decided_at: Instant,
    pub progression_decided_by: ActorId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progression_notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "endReason", rename_all = "lowercase")]
pub enum End {
    Transferred,
    Withdrawn,
    Completed {
        #[serde(flatten)]
        progression: Option<Progression>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "status",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum Status {
    Active,
    Closed {
        #[serde(serialize_with = "crate::domain::serialize_instant")]
        ended_at: Instant,
        closed_by: ActorId,
        #[serde(flatten)]
        reason: End,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Enrollment {
    pub id: EnrollmentId,
    pub student_id: StudentId,
    pub class_group_id: ClassId,
    pub academic_year_id: YearId,
    pub enrollment_index: u32,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub enrolled_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_enrollment_id: Option<EnrollmentId>,
    #[serde(flatten)]
    state: Status,
}

impl Enrollment {
    pub fn start(
        id: EnrollmentId,
        student: StudentId,
        class: &Class,
        index: u32,
        enrolled_at: Instant,
        created_at: Instant,
    ) -> Result<Self> {
        if index == 0 {
            return Err(Error::Invalid(
                "enrollmentIndex must be a strictly positive integer",
            ));
        }
        Ok(Self {
            id,
            student_id: student,
            class_group_id: class.id.clone(),
            academic_year_id: class.academic_year_id.clone(),
            enrollment_index: index,
            enrolled_at,
            created_at,
            previous_enrollment_id: None,
            state: Status::Active,
        })
    }
    pub fn end_reason(&self) -> Option<&'static str> {
        match &self.state {
            Status::Active => None,
            Status::Closed { reason, .. } => Some(match reason {
                End::Withdrawn => "withdrawn",
                End::Transferred => "transferred",
                End::Completed { .. } => "completed",
            }),
        }
    }
    pub fn ended_at(&self) -> Option<Instant> {
        match &self.state {
            Status::Active => None,
            Status::Closed { ended_at, .. } => Some(*ended_at),
        }
    }
    pub fn active(&self) -> bool {
        matches!(self.state, Status::Active)
    }
    pub fn ensure_active(&self) -> Result<()> {
        if self.active() {
            Ok(())
        } else {
            Err(Error::Conflict(
                "ENROLLMENT_NOT_ACTIVE",
                format!(
                    "Enrollment {} is not the student's active enrollment",
                    self.id
                ),
            ))
        }
    }
    pub fn close(mut self, at: Instant, actor: ActorId, reason: End) -> Result<Self> {
        self.ensure_active()?;
        if at < self.enrolled_at {
            return Err(Error::Invalid("endedAt must not be before enrolledAt"));
        }
        self.state = Status::Closed {
            ended_at: at,
            closed_by: actor,
            reason,
        };
        Ok(self)
    }
    pub fn promote(
        self,
        source: &Class,
        target: &Class,
        change: Promotion,
        actor: &ActorId,
        index: u32,
        now: Instant,
    ) -> Result<(Self, Self)> {
        self.ensure_active()?;
        if source.id != self.class_group_id
            || source.school_id != target.school_id
            || target.id != change.next_class_group_id
            || self.id != change.enrollment_id
        {
            return Err(Error::Forbidden);
        }
        if target.id == source.id {
            return Err(Error::Conflict(
                "SUCCESSOR_ENROLLMENT_SAME_CLASS_GROUP",
                "A successor enrollment must target a different class group".into(),
            ));
        }
        if target.grade_order <= source.grade_order {
            return Err(Error::Conflict(
                "INVALID_PROMOTION_TARGET",
                "Promotion target must belong to a higher grade level".into(),
            ));
        }
        let completed = self
            .close(
                change.effective_at,
                actor.clone(),
                End::Completed { progression: None },
            )?
            .decide(
                Decision::Promoted,
                actor,
                change.decided_at.unwrap_or(change.effective_at),
                change.notes,
            )?;
        let next = completed.successor(target, change.next_enrollment_id, index, now)?;
        Ok((completed, next))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Enroll {
    pub id: EnrollmentId,
    pub student_id: StudentId,
    pub class_group_id: ClassId,
    pub enrolled_at: Option<Instant>,
    pub created_at: Option<Instant>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Promotion {
    pub enrollment_id: EnrollmentId,
    pub next_enrollment_id: EnrollmentId,
    pub next_class_group_id: ClassId,
    pub effective_at: Instant,
    pub decided_at: Option<Instant>,
    pub notes: Option<String>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloseReason {
    Completed,
    Transferred,
    Withdrawn,
}
impl From<CloseReason> for End {
    fn from(value: CloseReason) -> Self {
        match value {
            CloseReason::Completed => Self::Completed { progression: None },
            CloseReason::Transferred => Self::Transferred,
            CloseReason::Withdrawn => Self::Withdrawn,
        }
    }
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseEnrollment {
    pub enrollment_id: EnrollmentId,
    pub end_reason: CloseReason,
    pub ended_at: Option<Instant>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordDecision {
    pub enrollment_id: EnrollmentId,
    pub decision: Decision,
    pub decided_at: Option<Instant>,
    pub notes: Option<String>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Graduate {
    pub enrollment_id: EnrollmentId,
    pub effective_at: Instant,
    pub decided_at: Option<Instant>,
    pub notes: Option<String>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub enrollment_id: EnrollmentId,
    pub effective_at: Instant,
    pub next_class_group_id: ClassId,
    pub next_enrollment_id: EnrollmentId,
    #[serde(default)]
    pub acknowledged_dropped_subject_ids: Vec<AcademicSubjectId>,
}
impl Enrollment {
    pub fn decide(
        mut self,
        decision: Decision,
        actor: &ActorId,
        at: Instant,
        notes: Option<String>,
    ) -> Result<Self> {
        let Status::Closed {
            reason: End::Completed { progression },
            ..
        } = &mut self.state
        else {
            return Err(Error::Invalid(
                "A progression decision requires a completed enrollment",
            ));
        };
        if progression.is_some() {
            return Err(Error::Conflict(
                "PROGRESSION_DECISION_ALREADY_RECORDED",
                format!("Enrollment {} already has a progression decision", self.id),
            ));
        }
        let notes = notes.map(|v| v.trim().to_owned());
        if notes.as_ref().is_some_and(|s| s.is_empty()) {
            return Err(Error::Invalid("progressionNotes must not be blank"));
        }
        *progression = Some(Progression {
            progression_decision: decision,
            progression_decided_by: actor.clone(),
            progression_decided_at: at,
            progression_notes: notes,
        });
        Ok(self)
    }
    pub fn successor(
        &self,
        target: &Class,
        id: EnrollmentId,
        index: u32,
        now: Instant,
    ) -> Result<Self> {
        let Status::Closed { ended_at, .. } = self.state else {
            return Err(Error::Invalid("A successor requires a closed enrollment"));
        };
        let mut next = Self::start(id, self.student_id.clone(), target, index, ended_at, now)?;
        next.previous_enrollment_id = Some(self.id.clone());
        Ok(next)
    }
}
