//! The solver runs between two independent authorized transactions.
use edaya_school::{
    domain::{
        Error, Instant, Result,
        timetable::{
            calendar::LessonSession,
            planning::{Input, Timetable},
        },
    },
    ports::{notifications::Notifications, timetable::LessonReplacement},
    services::{notifications, timetable::scheduling::Generation},
};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Snapshot {
    pub input: Input,
    pub revision: Vec<u8>,
}

fn revision(generation: &Generation) -> Result<Vec<u8>> {
    use sha2::{Digest, Sha256};
    let bytes = serde_json::to_vec(generation).map_err(|_| Error::Storage)?;
    Ok(Sha256::digest(bytes).to_vec())
}
pub fn snapshot(generation: Generation) -> Result<Snapshot> {
    Ok(Snapshot {
        revision: revision(&generation)?,
        input: generation.input,
    })
}
pub fn commit(
    repo: &(impl LessonReplacement + Notifications),
    current: &Generation,
    expected: &[u8],
    sessions: &[Vec<LessonSession>],
    now: Instant,
) -> Result<()> {
    if revision(current)? != expected {
        return Err(Error::Conflict(
            "TIMETABLE_INPUT_CHANGED",
            "The timetable or its inputs changed during generation. Generate again.".into(),
        ));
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
    let Snapshot { input, revision } = port.prepare().await?;
    let one = input.command.class_group_id.is_some();
    let result = input.plan(port.now(), || port.next_id())?;
    drop(input);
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
