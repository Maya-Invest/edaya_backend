use std::collections::BTreeMap;

use crate::{Sql, Store, common::encode};
use edaya_school::domain::{ClassId, Error, Profile, Result};

use edaya_school::domain::read_models::home::{Event, Highlights};
use edaya_school::ports::read_models::{Home, Window};

impl<D: Sql> Home for Store<D> {
    fn highlights(
        &self,
        profile: &Profile,
        q: &Window,
        class: Option<&ClassId>,
    ) -> Result<Highlights> {
        self.query(
            include_str!("sql/highlights.sql"),
            &[
                q.student.as_str(),
                q.year.as_str(),
                &q.start.to_rfc3339(),
                &q.end.to_rfc3339(),
                &q.now.to_rfc3339(),
                profile.subject_id.as_str(),
                class.map_or("", ClassId::as_str),
                profile.actor_id.as_str(),
                profile.school_id.as_str(),
            ],
        )?
        .pop()
        .ok_or(Error::Storage)
    }
    fn timetable(&self, q: &Window) -> Result<Vec<Event>> {
        self.query(
            include_str!("sql/timetable.sql"),
            &[
                q.student.as_str(),
                q.year.as_str(),
                &q.start.to_rfc3339(),
                &q.end.to_rfc3339(),
                &q.now.to_rfc3339(),
                &q.today.to_rfc3339(),
            ],
        )
    }
    fn place(&self, events: &mut [Event]) -> Result<()> {
        if events.is_empty() {
            return Ok(());
        }
        let rows: Vec<(String, Option<String>)> =
            self.query(include_str!("sql/rooms.sql"), &[&encode(&events)?])?;
        let mut rooms: BTreeMap<_, _> = rows.into_iter().collect();
        for event in events {
            event.room = rooms.remove(&event.id).flatten();
        }
        Ok(())
    }
}
