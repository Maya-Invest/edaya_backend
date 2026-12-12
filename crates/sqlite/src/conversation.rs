use super::{Sql, Store, digest, encode};
use chrono::SecondsFormat;
use edaya_application::conversation::Threads;
use edaya_domain::{
    ActorId, ClassId, Error, Instant, Kind, Profile, Result, StudentId, YearId, conversation::*,
};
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
impl<D: Sql> Store<D> {
    fn scoped<T: DeserializeOwned>(
        &self,
        s: &Scope<'_>,
        q: &Query,
        id: &str,
        suffix: &str,
    ) -> Result<Vec<T>> {
        let sql = format!("{} {suffix}", include_str!("threads.sql"));
        self.query(
            &sql,
            &[
                s.profile.school_id.as_str(),
                role(s.profile),
                s.profile.actor_id.as_str(),
                &s.now.to_rfc3339_opts(SecondsFormat::Millis, true),
                if s.school { "1" } else { "0" },
                if s.review { "1" } else { "0" },
                &encode(q)?,
                id,
            ],
        )
    }
    fn visible_threads(&self, scope: &Scope<'_>, query: &Query, id: &str) -> Result<Vec<Live>> {
        let order = if query.order == Order::Latest {
            "updated DESC,id"
        } else {
            "CASE WHEN status='awaiting_school' THEN 0 ELSE 1 END,awaiting,id"
        };
        let suffix=format!("SELECT json_array(json(doc),family,teaching,unread) AS doc FROM visible ORDER BY {order}
        LIMIT coalesce(?7->>'$.limit',25) OFFSET ?7->>'$.offset'");
        let rows: Vec<(Thread, u8, u8, u8)> = self.scoped(scope, query, id, &suffix)?;
        Ok(rows
            .into_iter()
            .map(|(thread, f, t, u)| Live {
                thread,
                family: f != 0,
                teaching: t != 0,
                unread: u != 0,
            })
            .collect())
    }
}
impl<D: Sql> Threads for Store<D> {
    fn family_active(&self, guardian: &ActorId, student: Option<&StudentId>) -> Result<bool> {
        Ok(!self.0.documents("SELECT guardian AS doc FROM enrolled_families WHERE guardian=?1 AND (?2='' OR student=?2) LIMIT 1",
            &[guardian.as_str(),student.map_or("",StudentId::as_str)])?.is_empty())
    }
    fn family_contacts(&self, student: &StudentId) -> Result<Vec<Contact>> {
        self.query("SELECT json_object('id',guardian,'name',guardian_name) AS doc FROM enrolled_families WHERE student=?",&[student.as_str()])
    }
    fn teaching_contacts(
        &self,
        student: &StudentId,
        year: Option<&YearId>,
        class: Option<&ClassId>,
        teacher: Option<&ActorId>,
        now: Instant,
    ) -> Result<Vec<AssignmentContact>> {
        self.query("SELECT json_object('teacher',json_object('id',teacher,'name',teacher_name),'assignment',id,'subject',subject) AS doc
         FROM teaching_relationships WHERE student=?1 AND (?2='' OR year=?2) AND (?3='' OR class=?3) AND (?4='' OR teacher=?4)
           AND starts<=julianday(?5) AND ends>julianday(?5) ORDER BY ordinal",
           &[student.as_str(),year.map_or("",YearId::as_str),class.map_or("",ClassId::as_str),teacher.map_or("",ActorId::as_str),&now.to_rfc3339_opts(SecondsFormat::Millis,true)])
    }
    fn thread_totals(&self, scope: &Scope<'_>, q: &Query) -> Result<Totals> {
        self.scoped(
            scope,
            q,
            "",
            "SELECT json_object('total',count(*),'unread',coalesce(sum(unread),0),
          'unresolved',coalesce(sum(status<>'resolved'),0)) AS doc FROM visible",
        )?
        .pop()
        .ok_or(Error::Storage)
    }
    fn threads(&self, scope: &Scope<'_>, q: &Query) -> Result<Vec<Live>> {
        self.visible_threads(scope, q, "")
    }
    fn thread(&self, scope: &Scope<'_>, id: &str) -> Result<Option<Live>> {
        Ok(self.visible_threads(scope, &Query::default(), id)?.pop())
    }
    fn notes(&self, id: &str, before: Option<u32>, limit: u32) -> Result<Vec<Note>> {
        let mut recent=self.query("SELECT doc FROM conversation_notes WHERE thread=?1 AND (?2='' OR sequence<CAST(?2 AS INTEGER)) ORDER BY sequence DESC LIMIT CAST(?3 AS INTEGER)",
            &[id,&before.map(|b|b.to_string()).unwrap_or_default(),&limit.to_string()])?;
        recent.reverse();
        Ok(recent)
    }
    fn mark(&self, p: &Profile, read: &Read) -> Result<()> {
        self.0.execute("INSERT INTO conversation_reads(thread,kind,actor,through) VALUES(?,?,?,CAST(? AS INTEGER))
          ON CONFLICT(thread,kind,actor) DO UPDATE SET through=max(through,excluded.through)",
            &[&read.conversation_id,role(p),p.actor_id.as_str(),&read.through_sequence.to_string()])
    }
    fn replay(&self, p: &Profile, cmd: &Command) -> Result<Option<String>> {
        let saved:Option<(String,String)>=self.query("SELECT json_array(digest,result->>'$.id') AS doc FROM command_receipts WHERE scope=?",&[&key(p,cmd)?])?.pop();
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
        self.0.execute("INSERT INTO conversations(doc,search) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc,search=excluded.search WHERE school=excluded.school",&[&encode(row)?,&search])?;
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
            self.0.execute("INSERT INTO command_outbox(scope,event,resource) VALUES(?,'conversation.message',?)",&[&scope,&format!("{}:{}",m.conversation_id,m.sequence)])?;
        }
        Ok(())
    }
}
