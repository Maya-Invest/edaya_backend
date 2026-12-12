use super::*;
use edaya_application::home::{Home, Window};
use edaya_domain::home::{Event, Highlights};

impl<D: Sql> Home for Store<D> {
    fn highlights(
        &self,
        profile: &Profile,
        q: &Window,
        class: Option<&ClassId>,
    ) -> Result<Highlights> {
        self.query(
            include_str!("highlights.sql"),
            &[
                q.student.as_str(),
                q.year.as_str(),
                &q.start.to_rfc3339(),
                &q.end.to_rfc3339(),
                &q.now.to_rfc3339(),
                profile.subject_id.as_str(),
                class.map_or("", ClassId::as_str),
                profile.actor_id.as_str(),
            ],
        )?
        .pop()
        .ok_or(Error::Storage)
    }
    fn timetable(&self, q: &Window) -> Result<Vec<Event>> {
        self.query(
            include_str!("timetable.sql"),
            &[
                q.student.as_str(),
                q.year.as_str(),
                &q.start.to_rfc3339(),
                &q.end.to_rfc3339(),
                &q.now.to_rfc3339(),
            ],
        )
    }
}
