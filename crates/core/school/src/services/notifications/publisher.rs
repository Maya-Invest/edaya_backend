use super::*;

pub fn materialize(repo: &impl Notifications, now: Instant) -> Result<()> {
    publish(repo, now, None)
}

/// The deduplicated projection receipt is the outbox for partitioned threads.
pub fn conversation_notice(repo: &impl Notifications, now: Instant, key: &str) -> Result<()> {
    publish(repo, now, Some(key))
}

fn publish(repo: &impl Notifications, now: Instant, note: Option<&str>) -> Result<()> {
    let mut events = if note.is_some() {
        Vec::new()
    } else {
        repo.pending_notices()?
    };
    if note.is_none() && events.is_empty() {
        return Ok(());
    }
    let school = repo.school_info()?;
    let locale = Communications::templates(repo)?.default_locale;
    let other = match locale {
        Locale::Fr => Locale::En,
        Locale::En => Locale::Fr,
    };
    // Resolve language by account. Run the second rendering pass
    // only in a school with an explicit override of the default.
    let translated = repo.uses_locale(other)?;
    let publisher = Publisher {
        repo,
        school: &school,
        locale,
        default: locale,
        translated,
        now,
    };
    let alternate = Publisher {
        locale: other,
        ..publisher
    };
    if let Some(key) = note {
        publisher.conversation(key)?;
        if translated {
            alternate.conversation(key)?;
        }
        return Ok(());
    }
    while !events.is_empty() {
        for event in events {
            publisher.handle(&event.1, &event.2)?;
            if translated {
                alternate.handle(&event.1, &event.2)?;
            }
            repo.consumed(&event, now)?;
        }
        events = repo.pending_notices()?;
    }
    Ok(())
}

pub(super) struct Publisher<'a, R> {
    pub(super) repo: &'a R,
    pub(super) school: &'a School,
    pub(super) locale: Locale,
    pub(super) default: Locale,
    pub(super) translated: bool,
    pub(super) now: Instant,
}
pub(super) type Vars = BTreeMap<&'static str, String>;
#[derive(PartialEq, Eq)]
pub(super) enum Audience<'a> {
    Attendance,
    Academic,
    Guardian,
    Submitter(&'a ActorId),
}
impl<R: Notifications> Publisher<'_, R> {
    pub(super) fn matches(&self, subject: &SubjectId) -> Result<bool> {
        Ok(!self.translated
            || self.repo.preferred_locale(subject)?.unwrap_or(self.default) == self.locale)
    }
    pub(super) fn send(
        &self,
        who: Recipient,
        event: &str,
        key: &str,
        content: Content,
        scope: Scope,
        vars: &Vars,
    ) -> Result<()> {
        if !self.matches(&who.subject_id)? {
            return Ok(());
        }
        let message = who.notice(&self.school.id, event, key, content, self.now);
        self.repo
            .enqueue(&message, &Context::new(scope, self.locale, &message, vars))
    }
    pub(super) fn family(
        &self,
        id: &StudentId,
        audience: Audience<'_>,
        event: &str,
        key: &str,
        mut vars: Vars,
    ) -> Result<()> {
        let Some(child) = self
            .repo
            .registered_student(id)?
            .filter(|s| s.school_id == self.school.id)
        else {
            return Ok(());
        };
        vars.insert("schoolName", self.school.name.clone());
        vars.insert(
            "studentName",
            format!("{} {}", child.first_name, child.last_name)
                .trim()
                .to_owned(),
        );
        let copy = render_inbox(event, self.locale, &vars)?;
        if audience == Audience::Academic
            && let Some(subject_id) = child.subject_id
        {
            self.send(
                Recipient {
                    kind: Kind::Student,
                    id: ActorId::new(id.as_str())?,
                    subject_id,
                },
                event,
                key,
                copy.clone(),
                Scope::Student(id.clone()),
                &vars,
            )?;
        }
        for (link, guardian) in self.repo.contacts_for(from_ref(id))? {
            if link.school_id != self.school.id
                || guardian.school_id != self.school.id
                || link.student_id != *id
                || link.guardian_id != guardian.id
                || !guardian.has_access
            {
                continue;
            }
            let allowed = match audience {
                Audience::Attendance => link.receives_attendance_alerts,
                Audience::Academic => link.receives_academic_reports,
                Audience::Guardian => true,
                Audience::Submitter(submitter) => guardian.id == *submitter,
            };
            if allowed && let Some(subject_id) = guardian.subject_id {
                self.send(
                    Recipient {
                        kind: Kind::Guardian,
                        id: guardian.id,
                        subject_id,
                    },
                    event,
                    key,
                    copy.clone(),
                    Scope::Student(id.clone()),
                    &vars,
                )?;
            }
        }
        Ok(())
    }
    fn handle(&self, event: &str, id: &str) -> Result<()> {
        let db = self.repo;
        match event {
            "attendance.recorded" => self.attendance(&SheetId::new(id)?, None),
            "attendance.corrected" => {
                let mark = crate::ports::corrections::Corrections::mark(db, id)?;
                self.attendance(&mark.sheet_id, Some(&mark))
            }
            "incident.recorded" => {
                let Some(link) = db.involvement(id)? else {
                    return Ok(());
                };
                let Some(row) = db
                    .incident(&link.incident_id)?
                    .filter(|r| r.school_id == self.school.id)
                else {
                    return Ok(());
                };
                self.family(
                    &link.student_id,
                    Audience::Guardian,
                    event,
                    &format!("{event}:{}:{}", row.id, link.student_id),
                    Vars::from([
                        ("incidentTitle", row.title),
                        ("incidentDescription", row.description),
                        (
                            "incidentDate",
                            self.locale.local_date(row.date, self.school)?,
                        ),
                        ("incidentKindLabel", self.locale.incident(row.kind)),
                    ]),
                )
            }
            "assessment.result_recorded" => self.marks(id, None),
            "assessment.result_corrected" => {
                if let Some(change) = db.grade_correction(id)? {
                    self.marks(&change.assessment_id, Some(&change.changes))?;
                }
                Ok(())
            }
            "report_card.published" | "report_card.revised" => {
                let mut revision = String::new();
                let result = if event == "report_card.revised" {
                    let Some(packet) = db.packet(id)? else {
                        return Ok(());
                    };
                    revision = format!(":{id}");
                    packet.projection.source_id
                } else {
                    id.into()
                };
                let Some(report) = db.report(&result)?.filter(|r| r.published()) else {
                    return Ok(());
                };
                let group = db.class(&report.class_group_id)?;
                let Some(term) = db
                    .periods()?
                    .into_iter()
                    .find(|p| p.id == report.period_id && p.school_id == self.school.id)
                else {
                    return Ok(());
                };
                let key = "report_card.published";
                self.family(
                    &report.student_id,
                    Audience::Academic,
                    key,
                    &format!("{key}:{result}{revision}"),
                    Vars::from([("periodName", term.name), ("classGroupName", group.name)]),
                )
            }
            "student_photo.reviewed" => {
                let Some(v) = db.submission(id)?.filter(|s| s.school_id == self.school.id) else {
                    return Ok(());
                };
                let audience = match v.status.as_str() {
                    "approved" => Audience::Guardian,
                    "rejected" => Audience::Submitter(&v.submitter_guardian_id),
                    _ => return Ok(()),
                };
                let key = format!("student_photo.{}", v.status);
                self.family(
                    &v.student_id,
                    audience,
                    &key,
                    &format!("{key}:{id}"),
                    Vars::from([("rejectionReason", v.rejection_reason.unwrap_or_default())]),
                )
            }
            "calendar.event_reminder" | "assessment.due_soon" => self.reminder(event, id),
            "conversation.message" => self.conversation(id),
            v if v.starts_with("family_feedback.") => self.feedback(event, id),
            _ => self.correction(event, id),
        }
    }
}
impl<R: Notifications> Publisher<'_, R> {
    pub(super) fn staff(&self) -> Result<Vec<Recipient>> {
        Ok(self
            .repo
            .members()?
            .into_iter()
            .filter(|m| m.school_id == self.school.id && m.is_active && m.account_kind == "human")
            .filter_map(|m| {
                Some(Recipient {
                    kind: Kind::Staff,
                    id: m.id,
                    subject_id: m.subject_id?,
                })
            })
            .collect())
    }
    pub(super) fn resolve(
        &self,
        r: &Recipient,
        year: Option<YearId>,
    ) -> Result<Option<crate::services::Session>> {
        let principal = Principal {
            subject: r.subject_id.clone(),
            assurance: Assurance::Verified,
            teacher_scope: None,
        };
        let selection = Selection {
            kind: Some(r.kind),
            actor_id: Some(r.id.clone()),
            year,
        };
        match current_session(self.repo, &self.school.id, &principal, selection, self.now) {
            Ok(s) => Ok(Some(s)),
            Err(Error::Storage) => Err(Error::Storage),
            Err(_) => Ok(None),
        }
    }
}
