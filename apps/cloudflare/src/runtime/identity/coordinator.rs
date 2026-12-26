use super::*;
use edaya_sqlite::identity::plan::{Lookup, Patch, Plan, Reads, identifier};
use edaya_sqlite::partition::Prepare;
use owner::Action;
use std::collections::BTreeMap;

#[derive(Debug)]
enum Failure {
    Retry,
    Fault(Fault),
}
impl From<Fault> for Failure {
    fn from(f: Fault) -> Self {
        Self::Fault(f)
    }
}
type Attempt<T> = std::result::Result<T, Failure>;

async fn rpc(env: &Env, key: Key, action: Action) -> Attempt<Value> {
    let mut res = partition::send(env, key, partition::Command::Identity(action))
        .await
        .map_err(|_| STORAGE)?;
    if res.status_code() != 200 {
        return Err(STORAGE.into());
    }
    let mut raw = res.json::<Value>().await.map_err(|_| STORAGE)?;
    if raw["busy"] == true {
        return Err(Failure::Retry);
    }
    Ok(raw.get_mut("value").ok_or(STORAGE)?.take())
}

async fn commit(
    env: &Env,
    patches: BTreeMap<Key, Patch>,
    transaction: Option<String>,
) -> Attempt<()> {
    if patches.is_empty() {
        return Ok(());
    }
    let owners: Vec<_> = patches.keys().cloned().collect();
    let leader = owners[0].clone();
    let id = transaction.unwrap_or_else(edaya_sqlite::generate_id);
    let deadline = now().timestamp_millis() + 30_000;
    let mut commit = true;
    for (i, (target, patch)) in patches.into_iter().enumerate() {
        let action = if owners.len() == 1 {
            Action::Write(patch)
        } else {
            Action::Stage(Prepare {
                id: id.clone(),
                owners: owners.clone(),
                deadline,
                patch: json!(patch),
            })
        };
        match rpc(env, target, action).await {
            Ok(v) if v == true => {}
            Ok(_) | Err(Failure::Retry) if i == 0 => return Err(Failure::Retry),
            Err(err) if i == 0 => return Err(err),
            _ => {
                commit = false;
                break;
            }
        }
    }
    if owners.len() > 1 && rpc(env, leader, Action::Finish(id, commit)).await? != true {
        return Err(Failure::Retry);
    }
    Ok(())
}

// A request replay can see its challenge before every peer has acknowledged
// the original decision. Only that decision's leader can attest completion.
async fn dispatch_otp(
    env: &Env,
    cfg: &Config,
    plan: Plan<'_>,
    out: &Output,
    at: i64,
) -> Attempt<Output> {
    let id = out.body["challenge"].as_str().ok_or(STORAGE)?;
    let owner = identifier(cfg, "otp", id);
    let record = plan.get("otp", id)?.ok_or(STORAGE)?;
    let mut patches = plan.patches();
    let transaction = if patches.is_empty() {
        let Some(marker) = record.get("dispatch") else {
            // Older Workers may already have sent this pending challenge.
            return Ok(Output {
                body: out.body.clone(),
                ..Default::default()
            });
        };
        let leader = serde_json::from_value(marker["leader"].clone()).map_err(|_| STORAGE)?;
        let tx = marker["transaction"].as_str().ok_or(STORAGE)?.to_owned();
        if rpc(env, leader, Action::Confirmed(tx.clone())).await? != true {
            return Err(STORAGE.into());
        }
        tx
    } else {
        let tx = edaya_sqlite::generate_id();
        let leader = patches.keys().next().ok_or(STORAGE)?.clone();
        let patch = patches.get_mut(&owner).ok_or(STORAGE)?;
        patch.updated_mut("otp", id)?["dispatch"] = json!({"transaction":tx,"leader":leader});
        commit(env, patches, Some(tx.clone())).await?;
        tx
    };
    let result = rpc(env, owner, Action::ClaimOtp(id.into(), transaction, at)).await?;
    Ok(serde_json::from_value(result).map_err(|_| STORAGE)?)
}

// The handle routes the request. Only the live Account can authorize it.
// Read all three records in one transaction, even on a warm Worker. Keep
// TOTP material local and pass only the requirement to the domain service.
async fn renew(env: &Env, cfg: &Config, call: &Call, at: i64, signing: &Value) -> Attempt<Output> {
    if call.credential.is_empty() {
        return Err(REAUTH.into());
    }
    let digest = edaya_identity::services::crypto::sha(&call.credential);
    let handle = identifier(cfg, "handle", &digest);
    let lookup = Lookup("handle".into(), digest.clone());
    let subject = rpc(env, handle.clone(), Action::Read(lookup.clone(), at)).await?;
    let id = subject.as_str().ok_or(REAUTH)?;
    let account = Key::Account(id.into());
    let (mut rows, request) = flow::renewal(
        call,
        enabled(env, "REQUIRE_PRIVILEGED_TOTP"),
        async || rpc(env, account.clone(), Action::SessionRows(digest.clone())).await,
        async |scope| Ok::<_, Failure>(teacher(env, scope, &subject).await?),
    )
    .await?;
    let mut reads = Reads::default();
    reads.insert(handle, lookup, Some(subject.clone()));
    reads.insert(
        account.clone(),
        Lookup("session".into(), digest),
        Some(rows["session"].take()),
    );
    let profile = rows["account"].take();
    reads.insert(
        account.clone(),
        Lookup("account".into(), id.into()),
        (!profile.is_null()).then_some(profile),
    );
    if !request.requires_totp {
        reads.insert(account, Lookup("security".into(), id.into()), None);
    }
    let plan = Plan::new(cfg, &request, &reads, signing);
    let service = Service {
        config: cfg,
        store: &plan,
        now: at,
    };
    let out = service.run(&request)?;
    if plan.missing().is_some() || !plan.patches().is_empty() {
        return Err(STORAGE.into());
    }
    Ok(out)
}

thread_local! { static VERIFIER:RefCell<Option<(String,Jwks)>>=const {RefCell::new(None)}; }
async fn attempt(
    env: &Env,
    cfg: &Config,
    call: &Call,
    at: i64,
    signing: &Value,
    fingerprint: &str,
) -> Attempt<Output> {
    if call.action == "maintenance" {
        return Ok(Output {
            body: json!([]),
            ..Default::default()
        });
    }
    if matches!(call.action.as_str(), "session" | "access-token") {
        return renew(env, cfg, call, at, signing).await;
    }
    let mut cache = Reads::default();
    if call.action == "authenticate" {
        let raw = &call.credential;
        let principal = VERIFIER.with(|cell| -> Answer<_> {
            let mut cached = cell.borrow_mut();
            if cached.as_ref().is_none_or(|(key, _)| key != fingerprint) {
                let plan = Plan::new(cfg, call, &cache, signing);
                let keys = Service {
                    config: cfg,
                    store: &plan,
                    now: at,
                }
                .jwks()?;
                *cached = Some((
                    fingerprint.to_owned(),
                    serde_json::from_value(keys).map_err(|_| STORAGE)?,
                ))
            }
            cached
                .as_ref()
                .ok_or(STORAGE)?
                .1
                .verify(raw, &cfg.origin, &cfg.origin, at / 1000)
                .map_err(|_| REAUTH)
        })?;
        let payload = raw.split('.').nth(1).ok_or(REAUTH)?;
        let claims: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).map_err(|_| REAUTH)?)
                .map_err(|_| REAUTH)?;
        let key = Key::Account(claims["sub"].as_str().ok_or(REAUTH)?.into());
        let live = rpc(env, key, Action::Session(claims, at)).await?;
        return Ok(flow::verified_session(&principal, &live)?);
    }
    for _ in 0..128 {
        let plan = Plan::new(cfg, call, &cache, signing);
        let service = Service {
            config: cfg,
            store: &plan,
            now: at,
        };
        let result = service.run(call);
        if let Some((owner, k)) = plan.missing() {
            let value = rpc(env, owner.clone(), Action::Read(k.clone(), at)).await?;
            cache.insert(owner, k, (!value.is_null()).then_some(value));
            continue;
        }
        let result = edaya_identity::services::transaction_outcome(result)?;
        if call.defer_otp
            && let Ok(out) = &result
            && out.body["lifecycle"] == "pending"
            && out.body["delivery"] == "pending"
        {
            return dispatch_otp(env, cfg, plan, out, at).await;
        }
        commit(env, plan.patches(), None).await?;
        return Ok(result?);
    }
    Err(STORAGE.into())
}

pub(super) async fn perform(env: &Env, call: &Call) -> Answer<Output> {
    let cfg = config(env).map_err(|_| STORAGE)?;
    #[cfg(feature = "local-fixtures")]
    let (cfg, offset) = if env.service("TEST_TRANSPORT").is_ok() {
        let controls: Value = providers::fixture(env, "controls", &Value::Null)
            .await
            .map_err(|_| STORAGE)?
            .json()
            .await
            .map_err(|_| STORAGE)?;
        let mut cfg = cfg;
        cfg.fixture_mfa_subjects =
            Some(serde_json::from_value(controls["subjects"].clone()).map_err(|_| STORAGE)?);
        cfg.privileged_totp = controls["adminMfa"] == true;
        (cfg, controls["offset"].as_i64().unwrap_or(0))
    } else {
        (cfg, 0)
    };
    #[cfg(not(feature = "local-fixtures"))]
    let offset = 0;
    let secret = env
        .secret("EDAYA_SIGNING_KEY")
        .map_err(|_| STORAGE)?
        .to_string();
    let fingerprint = edaya_identity::services::crypto::sha(&secret);
    let signing = json!(cfg.seal("signing", &secret)?);
    for retry in 0..6 {
        match attempt(
            env,
            &cfg,
            call,
            now().timestamp_millis() + offset,
            &signing,
            &fingerprint,
        )
        .await
        {
            Ok(out) => return Ok(out),
            Err(Failure::Fault(f)) => return Err(f),
            Err(Failure::Retry) => {
                worker::Delay::from(std::time::Duration::from_millis(5 << retry)).await
            }
        }
    }
    Err(STORAGE)
}

// The historical rate rule counts the union of account and destination
// attempts. One shared nonce prevents a request present on both counting twice.
pub(crate) async fn reserve_contact(
    env: &Env,
    account: &str,
    medium: &Value,
    address: &str,
) -> Result<bool> {
    let cfg = config(env)?;
    let subject = Lookup("contact_send".into(), account.into());
    let destination = Lookup(
        "contact_send".into(),
        cfg.digest(&format!("{medium}/{address}")),
    );
    let targets = [
        (Key::Account(account.to_owned()), subject),
        (
            identifier(&cfg, &destination.0, &destination.1),
            destination,
        ),
    ];
    'retry: for _ in 0..6 {
        let at = now().timestamp_millis();
        let nonce = edaya_sqlite::generate_id();
        let mut window = edaya_application::messaging::ContactWindow::new(at, nonce);
        let mut patches = BTreeMap::new();
        for (owner, lookup) in &targets {
            let value = match rpc(env, owner.clone(), Action::Read(lookup.clone(), at)).await {
                Ok(v) => v,
                Err(Failure::Retry) => continue 'retry,
                Err(_) => return Err(unavailable()),
            };
            let prior = (!value.is_null()).then_some(value);
            let history: BTreeMap<String, i64> = match &prior {
                None => BTreeMap::new(),
                Some(v) => serde_json::from_value(v.clone())?,
            };
            let (history, expires) = window.stage(history);
            patches.insert(
                owner.clone(),
                Patch {
                    reads: vec![(lookup.clone(), prior)],
                    updates: vec![(lookup.clone(), Some(json!(history)), expires)],
                },
            );
        }
        if !window.allowed() {
            return Ok(false);
        }
        match commit(env, patches, None).await {
            Ok(()) => return Ok(true),
            Err(Failure::Retry) => continue,
            Err(_) => return Err(unavailable()),
        }
    }
    Err(unavailable())
}
