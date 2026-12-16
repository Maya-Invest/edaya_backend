//! Only the addressed owner can examine or apply these rows. Keep the
//! synchronous domain service inside a single local transaction for bearer checks.
use super::*;
use edaya_sqlite::identity::plan::{Lookup, Patch, identifier};
use edaya_sqlite::partition::{Partition, Prepare};

#[derive(serde::Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Action {
    Read(Lookup, i64),
    Session(Value, i64),
    SessionRows(String),
    Write(Patch),
    Stage(Prepare),
    Finish(String, bool),
}
fn matches_key(key: &Key, cfg: &Config, lookup: &Lookup, value: Option<&Value>) -> bool {
    let Lookup(kind, row) = lookup;
    match key {
        Key::Account(id) => match kind.as_str() {
            "account" | "security" | "language" | "sessions" | "contact_send" => row == id,
            "session" | "audit" => value.is_none_or(|v| v["accountId"] == *id),
            "terms" => row.starts_with(&format!("{id}:")),
            "outbox" => value.is_none_or(|v| v["accountId"] == *id || v["resourceId"] == *id),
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
                    | "progress"
                    | "snapshot"
            ) && *key == identifier(cfg, kind, row)
        }
        _ => false,
    }
}
fn valid_patch(db: &Driver, key: &Key, cfg: &Config, patch: &Patch) -> domain::Result<bool> {
    if patch
        .reads
        .iter()
        .any(|(k, v)| !matches_key(key, cfg, k, v.as_ref()))
        || patch
            .updates
            .iter()
            .any(|(k, v, _)| !matches_key(key, cfg, k, v.as_ref()) || k.0 == "sessions")
    {
        return Err(Error::Forbidden);
    }
    patch.current(db).map_err(|_| Error::Storage)
}
pub(crate) fn apply(db: &Driver, patch: &Value) -> domain::Result<()> {
    let patch: Patch = serde_json::from_value(patch.clone()).map_err(|_| Error::Storage)?;
    patch.apply(db).map_err(|_| Error::Storage)
}
pub(crate) async fn run(state: &State, env: &Env, key: Key, action: Action) -> Result<Response> {
    if !matches!(key, Key::Account(_) | Key::Identifier(..)) {
        return reply(Err(Error::Forbidden));
    }
    let cfg = config(env)?;
    let finish = if let Action::Finish(id, _) = &action {
        Some(id.clone())
    } else {
        None
    };
    if !matches!(
        action,
        Action::Read(..) | Action::Session(..) | Action::SessionRows(_)
    ) {
        wake_before(state, 1000).await?;
    }
    let target = key.clone();
    let result = edaya_sqlite_do::transaction(state, move |db| {
        let repo = Partition::open(&db, &target)?;
        let now = now().timestamp_millis();
        let value = match action {
            Action::Stage(p) => json!(repo.stage(&p, now, |db, body| {
                valid_patch(
                    db,
                    &target,
                    &cfg,
                    &serde_json::from_value(body.clone()).map_err(|_| Error::Forbidden)?,
                )
            })?),
            Action::Finish(id, commit) => json!(repo.finish(&id, commit, now, apply)?),
            _ if !repo.available()? => return Ok(json!({"busy":true})),
            Action::Read(lookup, at) => {
                if !matches_key(&target, &cfg, &lookup, None) {
                    return Err(Error::Forbidden);
                }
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
                let store = IdentityStore(&db);
                let Some(session) = store.get("session", &digest).map_err(|_| Error::Storage)? else {
                    return Ok(json!({"value":null}));
                };
                if session["accountId"] != *id {
                    return Err(Error::Forbidden);
                }
                let account = store.get("account", id).map_err(|_| Error::Storage)?;
                let security = store.get("security", id).map_err(|_| Error::Storage)?;
                json!({"session":session,"account":account,"totp":security.is_some_and(|v| v["secret"].is_string())})
            }
            Action::Session(body, at) => {
                if !matches!(&target,Key::Account(id) if body["sub"]==*id) {
                    return Err(Error::Forbidden);
                }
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
                let current = valid_patch(&db, &target, &cfg, &patch)?;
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
    {
        partition::flush(state, env).await?;
        let db = Driver(state.storage().sql());
        if !Partition::open(&db, &key)
            .and_then(|r| r.acknowledged(&id))
            .map_err(|_| unavailable())?
        {
            return reply(Err(Error::Storage));
        }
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
    for item in jobs {
        if push_projection(env, &item).await.is_ok() {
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
            .map_err(|_| unavailable())?;
        }
    }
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
