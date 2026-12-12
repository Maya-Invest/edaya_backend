//! Project committed school actions into the inbox in the same transaction.
//! Only the delivery transport runs outside that transaction.
use crate::{
    Selection, communications::Communications, conversation::Threads, current_session,
    documents::Documents,
};
use edaya_domain::{
    attendance::{Mark, Record},
    communications::{Content, Locale, Recipient, render_inbox},
    conversation::{Destination, Thread},
    dispatch::{Context, Scope},
    family::{Guardian, GuardianLink},
    *,
};
use std::{collections::BTreeMap, slice::from_ref};

pub type Event = (String, String, String);
pub trait Notifications:
    Communications + Documents + Threads + crate::feedback::Feedback + crate::school_life::SchoolLife
{
    fn cancel_scheduled(&self, key: &str) -> Result<()>;
    fn reschedule(&self, key: &str, ids: &[String], at: Instant) -> Result<()>;
    fn pending_notices(&self) -> Result<Vec<Event>>;
    fn consumed(&self, event: &Event, now: Instant) -> Result<()>;
    fn contacts_for(&self, students: &[StudentId]) -> Result<Vec<(GuardianLink, Guardian)>>;
    fn conversation_by_id(&self, id: &str) -> Result<Option<Thread>>;
}

pub fn materialize(repo: &impl Notifications, now: Instant) -> Result<()> {
    let mut events = repo.pending_notices()?;
    if events.is_empty() {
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

struct Publisher<'a, R> {
    repo: &'a R,
    school: &'a School,
    locale: Locale,
    default: Locale,
    translated: bool,
    now: Instant,
}
type Vars = BTreeMap<&'static str, String>;
#[derive(PartialEq, Eq)]
enum Audience<'a> {
    Attendance,
    Academic,
    Guardian,
    Submitter(&'a ActorId),
}
impl<R: Notifications> Publisher<'_, R> {
    fn matches(&self, subject: &SubjectId) -> Result<bool> {
        Ok(!self.translated
            || self.repo.preferred_locale(subject)?.unwrap_or(self.default) == self.locale)
    }
    fn send(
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
    fn family(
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
                let mark = crate::corrections::Corrections::mark(db, id)?;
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
    fn attendance(&self, id: &SheetId, correction: Option<&Record>) -> Result<()> {
        const KEY: &str = "attendance.recorded";
        let Some(sheet) = self
            .repo
            .sheet(id)?
            .filter(|s| s.school_id == self.school.id)
        else {
            return Ok(());
        };
        let data;
        let records = if let Some(row) = correction {
            from_ref(row)
        } else {
            data = crate::attendance::Attendance::records(self.repo, id)?;
            &data[..]
        };
        if correction.is_none() && records.iter().all(|v| v.entry.status == Mark::Present) {
            return Ok(());
        }
        let group = self.repo.class(&sheet.class_group_id)?;
        let (title, start, end) = if let Some(lesson) = sheet.lesson_session_id {
            let q = crate::calendar::LessonScope {
                lessons: vec![lesson],
                classes: vec![],
                subjects: vec![],
            };
            let Some(l) = self
                .repo
                .sessions(&q, None)?
                .pop()
                .filter(|l| l.class_group_id == group.id && l.school_id == self.school.id)
            else {
                return Ok(());
            };
            (l.display_label, l.starts_at, l.ends_at)
        } else {
            (
                self.locale.choose("Appel du jour", "Daily attendance"),
                sheet.date,
                sheet.date + chrono::Duration::days(1),
            )
        };
        for row in records {
            let entry = &row.entry;
            if correction.is_none() && entry.status == Mark::Present {
                continue;
            }
            let (status, label) = self.locale.attendance(entry.status);
            let suffix = correction.map_or_else(String::new, |m| {
                format!(":{}", documents::iso(m.updated_at))
            });
            let key = format!("{KEY}:{}:{id}:{status}{suffix}", entry.student_id);
            let time = self.locale.local_time(start, self.school)?;
            self.family(
                &entry.student_id,
                Audience::Attendance,
                KEY,
                &key,
                Vars::from([
                    ("statusLabel", label),
                    ("status", status.into()),
                    ("sessionDate", self.locale.local_date(start, self.school)?),
                    ("sessionTitle", title.clone()),
                    (
                        "sessionTimeRange",
                        format!("{time}–{}", self.locale.local_time(end, self.school)?),
                    ),
                    ("sessionTime", time),
                    ("classGroupName", group.name.clone()),
                ]),
            )?;
        }
        Ok(())
    }
    fn marks(&self, id: &str, changes: Option<&[assessments::Change]>) -> Result<()> {
        const KEY: &str = "assessment.result_recorded";
        let Some(sheet) = self
            .repo
            .assessment(id)?
            .filter(|s| s.marks_status == assessments::Stage::Submitted)
        else {
            return Ok(());
        };
        let group = self.repo.class(&sheet.class_group_id)?;
        let program = self.repo.program(Some(&group.academic_year_id))?;
        let name = program
            .offerings
            .iter()
            .find(|o| o.id == sheet.class_subject_id && o.class_group_id == group.id)
            .and_then(|o| program.subjects.iter().find(|s| s.id == o.subject_id))
            .map_or("", |s| &s.name);
        let period = self
            .repo
            .periods()?
            .into_iter()
            .find(|p| p.id == sheet.period_id)
            .map(|p| p.name)
            .unwrap_or_default();
        for row in self.repo.assessment_results(from_ref(&sheet.id))? {
            if changes.is_some_and(|set| !set.iter().any(|c| c.result_id == row.id)) {
                continue;
            }
            let display = row.score.map_or_else(
                || self.locale.choose("Enregistrée", "Recorded"),
                |s| format!("{s}/{}", sheet.max_score),
            );
            let key = format!("{KEY}:{}:{}", row.id, row.revision);
            self.family(
                &row.student_id,
                Audience::Academic,
                KEY,
                &key,
                Vars::from([
                    ("assessmentTitle", sheet.title.clone()),
                    ("subjectName", name.into()),
                    ("periodName", period.clone()),
                    (
                        "score",
                        row.score.map(|v| v.to_string()).unwrap_or_default(),
                    ),
                    ("maxScore", sheet.max_score.to_string()),
                    ("scoreDisplay", display),
                ]),
            )?;
        }
        Ok(())
    }
}
impl<R: Notifications> Publisher<'_, R> {
    fn staff(&self) -> Result<Vec<Recipient>> {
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
    fn resolve(&self, r: &Recipient, year: Option<YearId>) -> Result<Option<crate::Session>> {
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
    fn conversation(&self, key: &str) -> Result<()> {
        let (id, seq) = key.rsplit_once(':').ok_or(Error::Storage)?;
        let seq = seq.parse::<u32>().map_err(|_| Error::Storage)?;
        let Some(thread) = self
            .repo
            .conversation_by_id(id)?
            .filter(|t| t.school_id == self.school.id)
        else {
            return Ok(());
        };
        let Some(row) = self
            .repo
            .notes(id, seq.checked_add(1), 1)?
            .pop()
            .filter(|r| r.sequence == seq)
        else {
            return Ok(());
        };
        let recipients = if row.author_kind != Kind::Guardian {
            let Some(g) = self
                .repo
                .registered_guardian(&thread.guardian_id)?
                .filter(|v| v.has_access && v.school_id == self.school.id)
            else {
                return Ok(());
            };
            let Some(subject_id) = g.subject_id else {
                return Ok(());
            };
            vec![Recipient {
                kind: Kind::Guardian,
                id: g.id,
                subject_id,
            }]
        } else if thread.destination == Destination::Teacher {
            let Some(teacher) = &thread.teacher_id else {
                return Ok(());
            };
            self.repo
                .teachers(Some(teacher))?
                .into_iter()
                .filter(|t| t.id == *teacher && t.is_active && t.school_id == self.school.id)
                .filter_map(|t| {
                    Some(Recipient {
                        kind: Kind::Teacher,
                        id: t.id,
                        subject_id: t.subject_id?,
                    })
                })
                .collect()
        } else {
            self.staff()?
        };
        for r in recipients {
            let Some(s) = self.resolve(&r, None)? else {
                continue;
            };
            let access = edaya_authorization::conversation::scope(&s.actor, true, self.now)?;
            if r.kind == Kind::Staff && !(access.school && access.reply) {
                continue;
            }
            if let Some(v) = self.repo.thread(&access, id)?
                && edaya_authorization::conversation::allowed(&access, &v).is_ok()
            {
                self.send(
                    r,
                    "conversation.message",
                    &format!("conversation.message:{key}"),
                    Content {
                        title: "EDAYA".into(),
                        text: self.locale.choose("Nouveau message", "New message"),
                    },
                    Scope::Conversation(id.into()),
                    &Vars::new(),
                )?;
            }
        }
        Ok(())
    }
    fn correction(&self, event: &str, id: &str) -> Result<()> {
        let (group, version, reason, author, workflow) = if event
            .contains("AssessmentMarksCorrection")
            || event == "assessment.correction_requested"
        {
            let Some(c) = self
                .repo
                .grade_correction(id)?
                .filter(|c| c.school_id == self.school.id)
            else {
                return Ok(());
            };
            let Some(row) = self.repo.assessment(&c.assessment_id)? else {
                return Ok(());
            };
            (
                row.class_group_id,
                c.version,
                c.reason,
                c.author_subject_id,
                "marks".to_owned(),
            )
        } else {
            let Some((c, _)) = self
                .repo
                .correction(id)?
                .filter(|(c, _)| c.school_id == self.school.id)
            else {
                return Ok(());
            };
            (
                c.class_group_id,
                c.version,
                c.reason,
                c.author_subject_id,
                c.workflow,
            )
        };
        let action = match event {
            "requestTeacherCorrection" => "requested",
            "reviseTeacherCorrection" => "revised",
            "assessment.correction_requested" => {
                if version == 0 {
                    "requested"
                } else {
                    "revised"
                }
            }
            "approveTeacherCorrection" | "approveAssessmentMarksCorrection" => "approved",
            "rejectTeacherCorrection" | "rejectAssessmentMarksCorrection" => "rejected",
            _ => return Ok(()),
        };
        let class = self.repo.class(&group)?;
        let mut recipients = vec![];
        if matches!(action, "requested" | "revised") {
            for r in self.staff()?.into_iter().filter(|r| r.subject_id != author) {
                let Some(s) = self.resolve(&r, Some(class.academic_year_id.clone()))? else {
                    continue;
                };
                if if workflow == "marks" {
                    s.actor.class_access("GRADE_VALIDATE", &class)
                } else {
                    crate::corrections::can_review(&s.actor, &class, &workflow)
                } {
                    recipients.push(r);
                }
            }
        } else if let Some(t) = self.repo.teachers(None)?.into_iter().find(|t| {
            t.school_id == self.school.id && t.is_active && t.subject_id.as_ref() == Some(&author)
        }) {
            recipients.push(Recipient {
                kind: Kind::Teacher,
                id: t.id,
                subject_id: author,
            });
        } else if let Some(r) = self.staff()?.into_iter().find(|r| r.subject_id == author) {
            recipients.push(r)
        }
        for who in recipients {
            self.send(
                who,
                &format!("teacher_correction.{action}"),
                &format!("teacher_correction:{id}:{version}:{action}"),
                self.locale.correction(action, &class.name, &reason)?,
                Scope::Correction(group.clone(), workflow.clone()),
                &Vars::new(),
            )?;
        }
        Ok(())
    }
}
impl<R: Notifications> Publisher<'_, R> {
    fn feedback(&self, event: &str, id: &str) -> Result<()> {
        let Some(round) = self.repo.round(id)? else {
            return Ok(());
        };
        let c = round.campaign;
        let mut counts = std::collections::HashMap::<ActorId, (Recipient, usize)>::new();
        let (event, source) = match event {
            "family_feedback.reminder.mid" => (
                "family_feedback.reminder",
                format!("family_feedback.reminder:{id}:mid"),
            ),
            "family_feedback.reminder.final" => (
                "family_feedback.reminder",
                format!("family_feedback.reminder:{id}:final"),
            ),
            "family_feedback.purge.warning" => (
                "family_feedback.purge_reminder",
                format!("family_feedback.purge_reminder:{id}"),
            ),
            "family_feedback.opened" | "family_feedback.published" => {
                (event, format!("{event}:{id}"))
            }
            _ => return Err(Error::Storage),
        };
        let mut purge_label = String::new();
        if event == "family_feedback.purge_reminder" {
            let Some(closed) = c.closed_at.or(c.cancelled_at) else {
                return Ok(());
            };
            let purge = closed + chrono::Duration::days(90);
            if c.answers_purged_at.is_some() || self.now >= purge {
                return Ok(());
            }
            purge_label = self.locale.local_date(purge, self.school)?;
            for r in self.staff()? {
                if self
                    .resolve(&r, Some(c.academic_year_id.clone()))?
                    .is_some_and(|s| {
                        s.actor
                            .feedback_access("FAMILY_FEEDBACK_CAMPAIGN_MANAGE")
                            .is_ok()
                    })
                {
                    counts.insert(r.id.clone(), (r, 0));
                }
            }
        } else if event != "family_feedback.published" {
            if c.status != feedback::State::Open || c.closes_at.is_some_and(|at| at <= self.now) {
                return Ok(());
            }
            let mut totals = std::collections::HashMap::<StudentId, usize>::new();
            for slot in self.repo.slots(id, None)? {
                if slot.completed_at.is_some() {
                    continue;
                }
                *totals.entry(slot.student_id).or_default() += 1;
            }
            for (l, g) in self
                .repo
                .contacts_for(&totals.keys().cloned().collect::<Vec<_>>())?
            {
                if g.school_id == self.school.id
                    && l.school_id == self.school.id
                    && g.has_access
                    && let Some(subject_id) = g.subject_id
                    && let Some(n) = totals.get(&l.student_id)
                {
                    counts
                        .entry(g.id.clone())
                        .or_insert((
                            Recipient {
                                kind: Kind::Guardian,
                                id: g.id,
                                subject_id,
                            },
                            0,
                        ))
                        .1 += n
                }
            }
        } else {
            let teachers = self.repo.teachers(None)?;
            for target in crate::feedback::Feedback::targets(self.repo, id)? {
                if let Some(t) = teachers.iter().find(|t| {
                    t.id == target.teacher_id && t.is_active && t.school_id == self.school.id
                }) && let Some(subject_id) = &t.subject_id
                {
                    counts
                        .entry(t.id.clone())
                        .or_insert((
                            Recipient {
                                kind: Kind::Teacher,
                                id: t.id.clone(),
                                subject_id: subject_id.clone(),
                            },
                            0,
                        ))
                        .1 += 1;
                }
            }
        }
        let label = c
            .closes_at
            .map(|date| self.locale.local_date(date, self.school))
            .transpose()?
            .unwrap_or_default();
        for (r, n) in counts.into_values() {
            let vars = Vars::from([
                ("schoolName", self.school.name.clone()),
                ("campaignTitle", c.title.clone()),
                ("closesAtLabel", label.clone()),
                ("targetCount", n.to_string()),
                ("pendingCount", n.to_string()),
                ("purgeAtLabel", purge_label.clone()),
                ("feedbackUrl", "{{feedbackUrl}}".into()),
            ]);
            self.send(
                r,
                event,
                &source,
                render_inbox(event, self.locale, &vars)?,
                Scope::Feedback(id.into()),
                &vars,
            )?;
        }
        Ok(())
    }
}
impl<R: Notifications> Publisher<'_, R> {
    fn reminder(&self, event: &str, id: &str) -> Result<()> {
        let key = format!("{event}:{id}");
        let db = self.repo;
        if self.locale == self.default {
            db.cancel_scheduled(&key)?;
        }
        let mut vars = Vars::from([("schoolName", self.school.name.clone())]);
        let mut recipients = Vec::new();
        let mut students = vec![];
        let at = if event == "calendar.event_reminder" {
            let Some(v) = db.calendar_event(id)?.filter(|r| {
                r.kind == "event"
                    && r.school_id == self.school.id
                    && r.end_date >= self.now
                    && r.scope_kind != "school"
            }) else {
                return Ok(());
            };
            let mut label = String::new();
            for c in db.classes()?.into_iter().filter(|c| v.applies(c)) {
                label = c.name.clone();
                students.extend(db.active_students(&c.id)?);
            }
            if v.scope_kind == "grade_level" {
                let Some(grade) = db.grades()?.into_iter().find(|g| {
                    v.scope_id.as_deref() == Some(g.id.as_str()) && g.school_id == self.school.id
                }) else {
                    return Ok(());
                };
                label = grade.name;
            }
            let mut range = self.locale.local_date(v.start_date, self.school)?;
            let end = self.locale.local_date(v.end_date, self.school)?;
            if end != range {
                range.push_str(&format!(" – {end}"));
            }
            vars.extend([
                ("eventTitle", v.title),
                ("dateRange", range),
                ("scopeLabel", label),
            ]);
            let ids = students.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
            for (link, g) in db.contacts_for(&ids)? {
                if g.has_access
                    && g.school_id == self.school.id
                    && link.school_id == self.school.id
                    && let Some(subject_id) = g.subject_id
                {
                    recipients.push(Recipient {
                        kind: Kind::Guardian,
                        id: g.id,
                        subject_id,
                    });
                }
            }
            v.start_date - chrono::Duration::hours(24)
        } else {
            let Some(row) = db
                .assessment(id)?
                .filter(|s| s.kind == assessments::Category::Homework && s.completed_at.is_none())
            else {
                return Ok(());
            };
            let Some(due) = row.due_at else { return Ok(()) };
            let class = db.class(&row.class_group_id)?;
            let ids = db.participants(&class.id, due, Some(&row.class_subject_id))?;
            students = db.students(&ids)?;
            if !students.iter().any(|s| s.subject_id.is_some()) {
                return Ok(());
            }
            let program = db.program(Some(&class.academic_year_id))?;
            let name = program
                .offerings
                .iter()
                .find(|o| o.id == row.class_subject_id)
                .and_then(|o| program.subjects.iter().find(|s| s.id == o.subject_id))
                .map_or("", |s| &s.name);
            let mut label = self.locale.local_date(due, self.school)?;
            if due.time() != chrono::NaiveTime::MIN {
                label.push_str(&self.locale.choose(" à ", " at "));
                label.push_str(&self.locale.local_time(due, self.school)?);
            }
            vars.extend([
                ("assessmentTitle", row.title),
                ("dueDateLabel", label),
                ("classGroupName", class.name),
                ("subjectName", name.into()),
            ]);
            due - chrono::Duration::days(3)
        };
        for s in students {
            if s.school_id == self.school.id
                && let Some(subject_id) = s.subject_id
            {
                recipients.push(Recipient {
                    kind: Kind::Student,
                    id: ActorId::new(s.id.as_str())?,
                    subject_id,
                });
            }
        }
        let copy = render_inbox(event, self.locale, &vars)?;
        let mut ids = std::collections::HashSet::new();
        for r in recipients {
            if self.matches(&r.subject_id)? && ids.insert(r.delivery_id(&self.school.id, &key)) {
                self.send(
                    r,
                    event,
                    &key,
                    copy.clone(),
                    Scope::Reminder(id.into()),
                    &vars,
                )?;
            }
        }
        db.reschedule(&key, &ids.into_iter().collect::<Vec<_>>(), at)
    }
}
