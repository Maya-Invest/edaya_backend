//! Route incoming changes through the owning transaction and preserve ordered receipts.
use super::*;

impl Recipient {
    pub(super) async fn receive(self, state: &State, env: &Env, event: Event) -> Result<Response> {
        if event.stream == ROWS {
            return self.project(state, env, event).await;
        }
        if event.stream == DECISIONS {
            wake_before(state, 1000).await?;
        }
        self.local(state, move |_, repo| {
            let outcome = if event.stream == DECISIONS {
                repo.deliver_decision(&event, identity::owner::apply)?
            } else {
                repo.receive(&event)?
            };
            Ok(json!(outcome))
        })
        .await
    }

    async fn project(self, state: &State, env: &Env, event: Event) -> Result<Response> {
        let key = self.0;
        let Key::School(id) = &key else {
            return reply(Err(Error::Forbidden));
        };
        let school = SchoolId::new(id).map_err(|_| dispatch::unavailable())?;
        let notify = !matches!(event.source, Key::SchoolNotifications(_));
        let target = school.clone();
        wake_before(state, 1000).await?;
        let response = access::guarded(state, env, move |db| {
            let repo = Partition::open(&db, &key)?;
            let outcome = repo.project_changes(&event)?;
            if outcome == Outcome::Applied && matches!(event.source, Key::Conversation(..)) {
                for resource in repo.projected_notes(&event)? {
                    edaya_school::services::notifications::conversation_notice(
                        &Store::open(&db, &target)?,
                        now(),
                        &resource,
                    )?;
                }
            }
            Ok(json!(outcome))
        })
        .await?;
        if response.status_code() == 200 && providers::available(env) && notify {
            dispatch::after_commit(env, state, Some(&school)).await;
        }
        Ok(response)
    }
}
