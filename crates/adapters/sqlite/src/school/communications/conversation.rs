use crate::{
    Sql, Store,
    common::{digest, encode},
};
use chrono::SecondsFormat;
use edaya_school::domain::{
    ActorId, ClassId, Error, Instant, Kind, Profile, Result, StudentId, YearId,
    communications::conversation::*,
};
use edaya_school::ports::communications::Threads;
use serde::de::DeserializeOwned;

fn key(p: &Profile, cmd: &Command) -> Result<String> {
    digest(&(
        &p.school_id,
        p.kind,
        &p.actor_id,
        &p.subject_id,
        cmd.name(),
        cmd.request(),
    ))
}

fn role(p: &Profile) -> &'static str {
    match p.kind {
        Kind::Guardian => "guardian",
        Kind::Teacher => "teacher",
        Kind::Staff => "staff",
        Kind::Student => "student",
    }
}

// Select from fixed predicates so SQLite can seek by guardian, teacher or
// destination before checking current family and assignment relationships.
fn visibility(scope: &Scope<'_>) -> &'static str {
    match scope.profile.kind {
        Kind::Guardian => "guardian = ?3 AND family",
        Kind::Teacher => "teacher = ?3 AND teaching",
        Kind::Staff if scope.school && scope.review => "destination IN ('school', 'teacher')",
        Kind::Staff if scope.school => "destination = 'school'",
        Kind::Staff if scope.review => "destination = 'teacher'",
        Kind::Staff | Kind::Student => "0",
    }
}

impl<D: Sql> Store<D> {
    fn scoped<T: DeserializeOwned>(
        &self,
        scope: &Scope<'_>,
        query: &Query,
        id: Option<&str>,
        select: &str,
    ) -> Result<Vec<T>> {
        let facts = include_str!("sql/threads.sql");
        let access = visibility(scope);
        let key = if id.is_some() { " AND id = ?6" } else { "" };
        let sql = format!("{facts}, visible AS (SELECT * FROM facts WHERE {access}{key}) {select}");
        let profile = scope.profile;
        let at = scope.now.to_rfc3339_opts(SecondsFormat::Millis, true);
        let filter = encode(query)?;
        let mut args = vec![
            profile.school_id.as_str(),
            role(profile),
            profile.actor_id.as_str(),
            &at,
            &filter,
        ];
        args.extend(id);
        self.query(&sql, &args)
    }

    fn visible_threads(
        &self,
        scope: &Scope<'_>,
        query: &Query,
        id: Option<&str>,
    ) -> Result<Vec<Live>> {
        let order = match query.order {
            Order::Latest => "updated DESC, id",
            Order::OldestAwaiting => {
                "CASE WHEN status = 'awaiting_school' THEN 0 ELSE 1 END, awaiting, id"
            }
        };
        let page = format!(
            "SELECT json_array(json(doc), family, teaching, unread) AS doc
             FROM visible ORDER BY {order}
             LIMIT coalesce(?5->>'$.limit', 25) OFFSET ?5->>'$.offset'"
        );
        let rows: Vec<(Thread, u8, u8, u8)> = self.scoped(scope, query, id, &page)?;
        Ok(rows
            .into_iter()
            .map(|(thread, family, teaching, unread)| Live {
                thread,
                family: family != 0,
                teaching: teaching != 0,
                unread: unread != 0,
            })
            .collect())
    }
}

impl<D: Sql> Threads for Store<D> {
    fn new_thread_id(&self) -> String {
        self.1.clone().unwrap_or_else(crate::generate_id)
    }
    fn family_active(&self, guardian: &ActorId, student: Option<&StudentId>) -> Result<bool> {
        let rows = self.0.documents(
            "SELECT guardian AS doc FROM enrolled_families
             WHERE guardian = ?1 AND (?2 = '' OR student = ?2) LIMIT 1",
            &[guardian.as_str(), student.map_or("", StudentId::as_str)],
        )?;
        Ok(!rows.is_empty())
    }

    fn family_contacts(&self, student: &StudentId) -> Result<Vec<Contact>> {
        self.query(
            "SELECT json_object('id', guardian, 'name', guardian_name) AS doc
             FROM enrolled_families WHERE student = ?",
            &[student.as_str()],
        )
    }

    fn teaching_contacts(
        &self,
        student: &StudentId,
        year: Option<&YearId>,
        class: Option<&ClassId>,
        teacher: Option<&ActorId>,
        now: Instant,
    ) -> Result<Vec<AssignmentContact>> {
        self.query(
            "SELECT json_object(
                'teacher', json_object('id', teacher, 'name', teacher_name),
                'assignment', id, 'subject', subject
             ) AS doc
             FROM teaching_relationships
             WHERE student = ?1 AND (?2 = '' OR year = ?2) AND (?3 = '' OR class = ?3)
               AND (?4 = '' OR teacher = ?4) AND starts <= julianday(?5) AND ends > julianday(?5)
             ORDER BY ordinal",
            &[
                student.as_str(),
                year.map_or("", YearId::as_str),
                class.map_or("", ClassId::as_str),
                teacher.map_or("", ActorId::as_str),
                &now.to_rfc3339_opts(SecondsFormat::Millis, true),
            ],
        )
    }

    fn thread_totals(&self, scope: &Scope<'_>, q: &Query) -> Result<Totals> {
        self.scoped(
            scope,
            q,
            None,
            "SELECT json_object(
                'total', count(*), 'unread', coalesce(sum(unread), 0),
                'unresolved', coalesce(sum(status <> 'resolved'), 0)
             ) AS doc FROM visible",
        )?
        .pop()
        .ok_or(Error::Storage)
    }

    fn threads(&self, scope: &Scope<'_>, q: &Query) -> Result<Vec<Live>> {
        self.visible_threads(scope, q, None)
    }

    fn thread(&self, scope: &Scope<'_>, id: &str) -> Result<Option<Live>> {
        if let Some(bound) = &self.1 {
            if bound != id {
                return Err(Error::Forbidden);
            }
            // Relationship facts come from the command-specific participant check.
            // Unread state and the current version always come from the thread.
            let rows: Vec<(Thread, u8)> = self.query(
                "SELECT json_array(json(c.doc), EXISTS (
                    SELECT 1 FROM conversation_notes m WHERE m.thread = c.id
                      AND m.sequence > coalesce((SELECT through FROM conversation_reads
                        WHERE thread = c.id AND kind = ?2 AND actor = ?3), 0)
                      AND ((?2 = 'guardian') <> (m.author = 'guardian'))
                 )) AS doc FROM conversations c WHERE c.id = ?1 AND c.school = ?4",
                &[
                    id,
                    role(scope.profile),
                    scope.profile.actor_id.as_str(),
                    scope.profile.school_id.as_str(),
                ],
            )?;
            return Ok(rows.into_iter().next().map(|(thread, unread)| Live {
                thread,
                family: false,
                teaching: false,
                unread: unread != 0,
            }));
        }
        Ok(self
            .visible_threads(scope, &Query::default(), Some(id))?
            .pop())
    }

    fn notes(&self, id: &str, before: Option<u32>, limit: u32) -> Result<Vec<Note>> {
        let limit = limit.to_string();
        let mut recent = match before {
            Some(sequence) => self.query(
                "SELECT doc FROM conversation_notes WHERE thread = ? AND sequence < CAST(? AS INTEGER)
                 ORDER BY sequence DESC LIMIT CAST(? AS INTEGER)",
                &[id, &sequence.to_string(), &limit],
            )?,
            None => self.query(
                "SELECT doc FROM conversation_notes WHERE thread = ?
                 ORDER BY sequence DESC LIMIT CAST(? AS INTEGER)",
                &[id, &limit],
            )?,
        };
        recent.reverse();
        Ok(recent)
    }

    fn mark(&self, p: &Profile, read: &Read) -> Result<()> {
        self.0.execute(
            "INSERT INTO conversation_reads(thread, kind, actor, through) VALUES(?, ?, ?, CAST(? AS INTEGER))
             ON CONFLICT(thread, kind, actor) DO UPDATE SET through = max(through, excluded.through)",
            &[&read.conversation_id, role(p), p.actor_id.as_str(), &read.through_sequence.to_string()],
        )
    }

    fn replay(&self, p: &Profile, cmd: &Command) -> Result<Option<String>> {
        let saved = self.query::<(String, String)>(
            "SELECT json_array(digest, result->>'$.id') AS doc FROM command_receipts WHERE scope = ?",
            &[&key(p, cmd)?],
        )?.pop();
        match saved {
            None => Ok(None),
            Some((hash, _)) if hash != digest(cmd)? => Err(Error::Conflict(
                "COMMAND_REPLAY_CONFLICT",
                "Request identity was already used with different input".into(),
            )),
            Some((_, id)) => Ok(Some(id)),
        }
    }

    fn commit(&self, p: &Profile, cmd: &Command, row: &Thread, note: Option<&Note>) -> Result<()> {
        let scope = key(p, cmd)?;
        let search = [
            Some(&row.subject),
            Some(&row.guardian_name),
            row.teacher_name.as_ref(),
            row.student_name.as_ref(),
            Some(&row.school_name),
        ]
        .into_iter()
        .flatten()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
        self.0.execute(
            "INSERT INTO conversations(doc, search) VALUES(?, ?)
             ON CONFLICT(id) DO UPDATE SET doc = excluded.doc, search = excluded.search
             WHERE school = excluded.school",
            &[&encode(row)?, &search],
        )?;
        self.0.execute(
            "INSERT INTO command_receipts(scope,digest,result) VALUES(?,?,json_object('id',?))",
            &[&scope, &digest(cmd)?, &row.id],
        )?;
        self.0.execute(
            "INSERT INTO command_audit(scope,action,actor,resource,recorded_at) VALUES(?,?,?,?,?)",
            &[
                &scope,
                cmd.name(),
                p.actor_id.as_str(),
                &row.id,
                &row.updated_at.to_rfc3339_opts(SecondsFormat::Millis, true),
            ],
        )?;
        if let Some(m) = note {
            self.0.execute(
                "INSERT INTO conversation_notes(doc,search) VALUES(?,?)",
                &[
                    &encode(m)?,
                    &format!("{} {}", m.body, m.author_name).to_lowercase(),
                ],
            )?;
            // The partitioned note itself is the durable notification intent.
            // School resolves recipients when it applies that note exactly once.
            if self.1.is_some() {
                return Ok(());
            }
            self.0.execute(
                "INSERT INTO command_outbox(scope, event, resource) VALUES(?, 'conversation.message', ?)",
                &[&scope, &format!("{}:{}", m.conversation_id, m.sequence)],
            )?;
        }
        Ok(())
    }
}
