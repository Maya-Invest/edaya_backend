//! Only the addressed owner can examine or apply these rows. Keep the
//! synchronous domain service inside a single local transaction for bearer checks.
use super::*;
use edaya_sqlite::identity::plan::{Lookup, Patch, identifier};
use edaya_sqlite::partition::{Decision, Partition, Prepare, valid};

#[derive(serde::Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Action {
    Read(Lookup, i64),
    Session(Value, i64),
    SessionRows(String),
    Write(Patch),
    Stage(Prepare),
    Finish(String, bool),
    Confirmed(String),
    ClaimOtp(String, String, i64),
}
fn matches_key(key: &Key, cfg: &Config, lookup: &Lookup, value: Option<&Value>) -> bool {
    let Lookup(kind, row) = lookup;
    match key {
        Key::Account(id) => match kind.as_str() {
            "account" => row == id && value.is_none_or(|v| v["id"] == *id),
            "language" => row == id && value.is_none_or(|v| v["accountId"] == *id),
            "security" | "sessions" | "contact_send" => row == id,
            "session" | "audit" => value.is_none_or(|v| v["accountId"] == *id),
            "terms" => {
                row.starts_with(&format!("{id}:")) && value.is_none_or(|v| v["accountId"] == *id)
            }
            "outbox" => match row.strip_prefix("language:") {
                Some(owner) => {
                    owner == id && value.is_none_or(|v| v["accountId"] == *id && v["id"].is_null())
                }
                None => value.is_none_or(|v| v["id"] == *row && v["resourceId"] == *id),
            },
            "sid" => true,
            _ => false,
        },
        Key::Identifier(..) => {
            matches!(
                kind.as_str(),
                "handle"
                    | "identifier"
                    | "provider"
                    | "provider_link"
                    | "external_v1"
                    | "social_flow"
                    | "request"
                    | "pending"
                    | "claim"
                    | "quick"
                    | "quick_active"
                    | "quick_latest"
                    | "quick_digest"
                    | "rate"
                    | "contact_send"
                    | "latest"
                    | "cooldown"
                    | "otp"
                    | "revoke"
            ) && *key == identifier(cfg, kind, row)
        }
        _ => false,
    }
}
fn matches_patch(key: &Key, cfg: &Config, patch: &Patch) -> bool {
    patch
        .reads
        .iter()
        .all(|(k, v)| matches_key(key, cfg, k, v.as_ref()))
        && patch
            .updates
            .iter()
            .all(|(k, v, _)| k.0 != "sessions" && matches_key(key, cfg, k, v.as_ref()))
}

fn identity_key(key: &Key) -> bool {
    matches!(key, Key::Account(_) | Key::Identifier(..))
}

impl Action {
    // Keep the decoded patch for the transaction. Only live state (including
    // patch reads and decision receipts) can authorize a write or replay.
    fn preflight(&self, key: &Key, cfg: &Config) -> domain::Result<Option<Patch>> {
        let allowed = match self {
            Self::Stage(plan) => {
                plan.validate_for(key, now().timestamp_millis())?;
                let patch = Patch::deserialize(&plan.patch).map_err(|_| Error::Forbidden)?;
                if plan.owners.iter().all(identity_key) && matches_patch(key, cfg, &patch) {
                    return Ok(Some(patch));
                }
                false
            }
            Self::Write(patch) => matches_patch(key, cfg, patch),
            Self::Read(lookup, _) => matches_key(key, cfg, lookup, None),
            Self::ClaimOtp(id, _, _) => *key == identifier(cfg, "otp", id),
            Self::Session(body, _) => matches!(key, Key::Account(id) if body["sub"] == *id),
            Self::SessionRows(_) => matches!(key, Key::Account(_)),
            Self::Finish(id, _) | Self::Confirmed(id) => valid(id),
        };
        allowed.then_some(None).ok_or(Error::Forbidden)
    }
}

pub(crate) fn apply(db: &Driver, patch: &Value) -> domain::Result<()> {
    let patch: Patch = serde_json::from_value(patch.clone()).map_err(|_| Error::Storage)?;
    patch.apply(db).map_err(|_| Error::Storage)
}
pub(crate) async fn run(state: &State, env: &Env, key: Key, action: Action) -> Result<Response> {
    if !identity_key(&key) {
        return reply(Err(Error::Forbidden));
    }
    let cfg = config(env)?;
    let staged = match action.preflight(&key, &cfg) {
        Ok(patch) => patch,
        Err(error) => return reply(Err(error)),
    };
    let finish = if let Action::Finish(id, _) = &action {
        Some(id.clone())
    } else {
        None
    };
    if !matches!(
        action,
        Action::Read(..) | Action::Session(..) | Action::SessionRows(_) | Action::Confirmed(_)
    ) {
        wake_before(state, 1000).await?;
    }
    let target = key.clone();
    let result = edaya_sqlite_do::transaction(state, move |db| {
        let repo = Partition::open(&db, &target)?;
        let now = now().timestamp_millis();
        let value = match action {
            Action::Stage(p) => json!(repo.stage(&p, now, |db, _| {
                staged
                    .ok_or(Error::Forbidden)?
                    .current(db)
                    .map_err(|_| Error::Storage)
            })?),
            Action::Finish(id, commit) => json!(repo.finish(&id, commit, now, apply)?),
            Action::Confirmed(id) => json!(
                matches!(repo.decision(&id)?, Some((_, Decision::Commit, _)))
                    && repo.acknowledged(&id)?
            ),
            _ if !repo.available()? => return Ok(json!({"busy":true})),
            Action::ClaimOtp(id, transaction, at) => {
                let service = Service {
                    config: &cfg,
                    store: &IdentityStore(&db),
                    now: now.max(at),
                };
                json!(
                    service
                        .claim_otp(&id, &transaction)
                        .map_err(|_| Error::Storage)?
                )
            }
            Action::Read(lookup, at) => {
                let store = IdentityStore(&db);
                if lookup.0 == "sessions" {
                    json!(store.sessions(&lookup.1, at).map_err(|_| Error::Storage)?)
                } else {
                    json!(
                        store
                            .get(&lookup.0, &lookup.1)
                            .map_err(|_| Error::Storage)?
                    )
                }
            }
            Action::SessionRows(digest) => {
                let Key::Account(id) = &target else {
                    return Err(Error::Forbidden);
                };
                flow::session_rows(&IdentityStore(&db), id, &digest)?
            }
            Action::Session(body, at) => {
                let store = IdentityStore(&db);
                let svc = Service {
                    config: &cfg,
                    store: &store,
                    now: at,
                };
                match svc.run(&command("check-session", body)) {
                    Ok(out) => out.body,
                    Err(STORAGE) => return Err(Error::Storage),
                    Err(_) => Value::Null,
                }
            }
            Action::Write(patch) => {
                let current = patch.current(&db).map_err(|_| Error::Storage)?;
                if current {
                    patch.apply(&db).map_err(|_| Error::Storage)?;
                }
                json!(current)
            }
        };
        Ok(json!({"value":value}))
    })
    .await;
    if let Some(id) = finish
        && result.is_ok()
        && !partition::flush_correlation(state, env, &id, "identity_finish").await?
    {
        return reply(Err(Error::Storage));
    }
    reply(result)
}

pub(crate) async fn alarm(state: &State, env: &Env, key: Key) -> Result<()> {
    let local = key.clone();
    let jobs = edaya_sqlite_do::transaction(state, move |db| {
        let repo = Partition::open(&db, &local)?;
        repo.recover(now().timestamp_millis())?;
        if !repo.available()? {
            return Ok(vec![]);
        }
        IdentityStore(&db)
            .clean(now().timestamp_millis())
            .map_err(|_| Error::Storage)
    })
    .await
    .map_err(|_| unavailable())?;
    flow::flush(
        jobs,
        async |item| push_projection(env, item).await,
        async |item| {
            let local = key.clone();
            edaya_sqlite_do::transaction(state, move |db| {
                let repo = Partition::open(&db, &local)?;
                if repo.available()? {
                    let k = if let Some(id) = item["id"].as_str() {
                        id.to_owned()
                    } else {
                        format!(
                            "language:{}",
                            item["accountId"].as_str().ok_or(Error::Storage)?
                        )
                    };
                    db.execute(
                        "DELETE FROM identity_rows WHERE kind='outbox' AND key=? AND doc=?",
                        &[&k, &item.to_string()],
                    )?;
                }
                Ok(())
            })
            .await
            .map_err(|_| unavailable())
        },
    )
    .await?;
    let db = Driver(state.storage().sql());
    let next=db.documents("SELECT cast(min(expires) as text) AS doc FROM identity_rows WHERE expires>0 HAVING min(expires) IS NOT NULL",&[]).map_err(|_|unavailable())?;
    if let Some(at) = next.first().and_then(|v| v.parse::<i64>().ok()) {
        wake_before(state, (at - now().timestamp_millis()).max(1000)).await?;
    }
    if !db
        .documents(
            "SELECT '1' AS doc FROM identity_rows WHERE kind='outbox' LIMIT 1",
            &[],
        )
        .map_err(|_| unavailable())?
        .is_empty()
    {
        wake_before(state, 30_000).await?;
    }
    Ok(())
}
