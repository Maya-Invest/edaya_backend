use super::*;

impl<R: Notifications> Publisher<'_, R> {
    pub(super) fn feedback(&self, event: &str, id: &str) -> Result<()> {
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
            for target in crate::ports::feedback::Feedback::targets(self.repo, id)? {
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
