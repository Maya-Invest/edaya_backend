//! The solver runs between two independent authorized transactions.
use edaya_school::{
    domain::{
        Error, Instant, Result,
        access::authorization::Actor,
        timetable::{
            calendar::LessonSession,
            planning::{Generate, Input, Timetable},
        },
    },
    ports::{
        notifications::Notifications,
        people::IdGenerator,
        timetable::{GenerationInputs, LessonReplacement},
    },
    services::{
        notifications,
        timetable::scheduling::{self, Generation},
    },
};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Snapshot {
    pub input: Input,
    pub revision: Vec<u8>,
    pub preview: bool,
    pub expected: Option<String>,
}
impl Snapshot {
    /// An accepted proposal is written only if the school is still as proposed.
    fn check(&self) -> Result<()> {
        match &self.expected {
            Some(expected) if *expected != hex(&self.revision) => Err(changed()),
            _ => Ok(()),
        }
    }
    /// Plan the lessons. A proposal lists what does not fit instead of refusing,
    /// so the school can read every subject and week at once.
    pub fn plan(mut self, now: Instant, next_id: impl FnMut() -> String) -> Result<Timetable> {
        self.check()?;
        let revision = hex(&self.revision);
        if self.preview {
            self.input.settings.strict = false;
        }
        let mut result = self.input.plan(now, next_id)?;
        result.revision = self.preview.then_some(revision);
        Ok(result)
    }
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
fn changed() -> Error {
    Error::Conflict(
        "TIMETABLE_INPUT_CHANGED",
        "The timetable or its inputs changed during generation. Generate again.".into(),
    )
}

fn revision(generation: &Generation) -> Result<Vec<u8>> {
    use sha2::{Digest, Sha256};
    let bytes = serde_json::to_vec(generation).map_err(|_| Error::Storage)?;
    Ok(Sha256::digest(bytes).to_vec())
}
pub fn snapshot(generation: Generation) -> Result<Snapshot> {
    Ok(Snapshot {
        revision: revision(&generation)?,
        preview: generation.input.command.preview,
        expected: generation.input.command.expected_revision.clone(),
        input: generation.input,
    })
}
/// Propose or write a plan inside one local transaction. Hosts that plan outside
/// the transaction use `snapshot` and `commit`.
pub fn run(
    repo: &(impl GenerationInputs + LessonReplacement + IdGenerator),
    actor: &Actor,
    command: Generate,
    now: Instant,
) -> Result<Timetable> {
    if !command.preview && command.expected_revision.is_none() {
        return scheduling::generate(repo, actor, command, now);
    }
    let current = snapshot(scheduling::prepare_generation(
        repo,
        actor,
        command.clone(),
    )?)?;
    if current.preview {
        return current.plan(now, || repo.generate_id());
    }
    current.check()?;
    scheduling::generate(repo, actor, command, now)
}

pub fn commit(
    repo: &(impl LessonReplacement + Notifications),
    current: &Generation,
    expected: &[u8],
    sessions: &[Vec<LessonSession>],
    now: Instant,
) -> Result<()> {
    if revision(current)? != expected {
        return Err(changed());
    }
    current.apply(repo, sessions.iter().map(Vec::as_slice))?;
    notifications::materialize(repo, now)
}

pub trait TimetablePlanning {
    type Error: From<Error>;
    async fn prepare(&mut self) -> std::result::Result<Snapshot, Self::Error>;
    fn now(&self) -> Instant;
    fn next_id(&self) -> String;
    async fn commit(
        &mut self,
        revision: Vec<u8>,
        sessions: Vec<&[LessonSession]>,
    ) -> std::result::Result<(), Self::Error>;
}
pub async fn generate<P: TimetablePlanning>(
    port: &mut P,
) -> std::result::Result<(bool, Timetable), P::Error> {
    let snapshot = port.prepare().await?;
    let one = snapshot.input.command.class_group_id.is_some();
    let preview = snapshot.preview;
    let revision = snapshot.revision.clone();
    let result = snapshot.plan(port.now(), || port.next_id())?;
    if preview {
        return Ok((one, result));
    }
    port.commit(
        revision,
        result
            .class_groups
            .iter()
            .map(|g| g.sessions.as_slice())
            .collect(),
    )
    .await?;
    Ok((one, result))
}
