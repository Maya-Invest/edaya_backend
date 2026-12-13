use super::*;

impl<R: Notifications> Publisher<'_, R> {
    pub(super) fn reminder(&self, event: &str, id: &str) -> Result<()> {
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
