use super::*;

impl<R: Notifications> Publisher<'_, R> {
    pub(super) fn conversation(&self, key: &str) -> Result<()> {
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
            let access = crate::domain::access::authorization::conversation::scope(
                &s.actor, true, self.now,
            )?;
            if r.kind == Kind::Staff && !(access.school && access.reply) {
                continue;
            }
            if let Some(v) = self.repo.thread(&access, id)?
                && crate::domain::access::authorization::conversation::allowed(&access, &v).is_ok()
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
    pub(super) fn correction(&self, event: &str, id: &str) -> Result<()> {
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
                    crate::services::corrections::can_review(&s.actor, &class, &workflow)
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
