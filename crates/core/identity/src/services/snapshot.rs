//! A frozen export. Each encrypted batch commits with the next expected digest.
//! Identity remains closed while the initial copy is in progress.
use super::*;
use std::collections::BTreeSet;

pub const TARGET: &str = "edaya-staging-rs";
pub const LIMIT: usize = 4 * 1024 * 1024;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Row {
    account: Account,
    security: Option<Security>,
    language: Option<Language>,
    providers: Vec<Provider>,
    terms: Vec<Terms>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Account {
    id: String,
    status: String,
    name: String,
    security_version: u32,
    created_at: i64,
    identifiers: Vec<Identifier>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Identifier {
    id: String,
    kind: String,
    value: String,
    verified_at: i64,
    recovery_eligible: bool,
    messaging_primary: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Security {
    secret: Option<String>,
    last_step: Option<i64>,
    recovery_hashes: Vec<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Language {
    locale: Option<String>,
    version: i64,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Provider {
    provider: String,
    subject: String,
    kind: String,
    value: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Terms {
    version: String,
    locale: String,
    document_hash: String,
    accepted_at: i64,
}
pub fn validate(config: &Config, rows: &[Row]) -> Result<()> {
    let mut unique = BTreeSet::new();
    if rows.is_empty() {
        return Err(INVALID);
    }
    for row in rows {
        let a = &row.account;
        if a.id.is_empty()
            || !unique.insert(format!("account:{}", a.id))
            || !matches!(
                a.status.as_str(),
                "active" | "disabled" | "pending_invitation"
            )
            || a.identifiers.is_empty() && a.status != "disabled"
        {
            return Err(INVALID);
        }
        for i in &a.identifiers {
            if normalize(&i.kind, &i.value)? != i.value
                || i.id.is_empty()
                || !unique.insert(format!("id:{}", i.id))
                || !unique.insert(format!("{}:{}", i.kind, i.value))
                || i.messaging_primary && !unique.insert(format!("primary:{}:{}", a.id, i.kind))
            {
                return Err(INVALID);
            }
        }
        if let Some(sec) = &row.security {
            if let Some(sealed) = &sec.secret {
                let secret = config.open("totp", sealed)?;
                if data_encoding::BASE32_NOPAD
                    .decode(secret.as_bytes())
                    .is_err()
                    || secret.is_empty()
                {
                    return Err(INVALID);
                }
            }
            if sec
                .recovery_hashes
                .iter()
                .any(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err(INVALID);
            }
        }
        for p in &row.providers {
            if !a
                .identifiers
                .iter()
                .any(|i| p.kind == i.kind && p.value == i.value)
                || !unique.insert(format!("provider:{}", json!([p.provider, p.subject])))
            {
                return Err(INVALID);
            }
        }
        if row.language.as_ref().is_some_and(|l| {
            l.version < 0 || l.locale.as_ref().is_some_and(|s| s != "fr" && s != "en")
        }) {
            return Err(INVALID);
        }
    }
    Ok(())
}
pub const BATCH: usize = 100;
pub struct Batch {
    pub rows: Vec<Row>,
    current: String,
    next: Option<String>,
}
pub fn seal(config: &Config, rows: &[Row], next: Option<&str>) -> Result<String> {
    if rows.len() > BATCH {
        return Err(INVALID);
    }
    validate(config, rows)?;
    let encrypted = config.seal(
        "migration/edaya-staging-rs/1",
        &json!({"target":TARGET,"rows":rows,"next":next}).to_string(),
    )?;
    if encrypted.len() > LIMIT {
        return Err(INVALID);
    }
    Ok(encrypted)
}
pub fn read(config: &Config, sealed: &str, digest: &str) -> Result<Batch> {
    if sealed.len() > LIMIT || sha(sealed) != digest {
        return Err(INVALID);
    }
    let mut payload: Value =
        serde_json::from_str(&config.open("migration/edaya-staging-rs/1", sealed)?)
            .map_err(|_| INVALID)?;
    if payload["target"] != TARGET {
        return Err(INVALID);
    }
    let rows: Vec<Row> = serde_json::from_value(payload["rows"].take()).map_err(|_| INVALID)?;
    validate(config, &rows)?;
    let next: Option<String> =
        serde_json::from_value(payload["next"].take()).map_err(|_| INVALID)?;
    if rows.len() > BATCH
        || next.as_ref().is_some_and(|n| {
            n.len() != 64 || !n.bytes().all(|b| b.is_ascii_hexdigit()) || n == digest
        })
    {
        return Err(INVALID);
    }
    Ok(Batch {
        rows,
        current: digest.into(),
        next,
    })
}
impl<S: Store> Service<'_, S> {
    pub fn import(&self, batch: &Batch, digest: &str, empty: bool) -> Result<usize> {
        let rows = &batch.rows;
        if let Some(marker) = self.store.get("snapshot", TARGET)? {
            return if marker == digest {
                Ok(0)
            } else {
                Err(INVALID)
            };
        }
        match self.store.get("progress", TARGET)? {
            Some(state) if state["root"] == digest && state["next"] == batch.current => (),
            None if empty && batch.current == digest => (),
            _ => return Err(INVALID),
        }
        for row in rows {
            let id = &row.account.id;
            if self.store.get("account", id)?.is_some() {
                return Err(INVALID);
            }
            self.put_account(&json!(row.account))?;
            if let Some(security) = &row.security {
                self.save("security", id, &json!(security), 0)?
            }
            if let Some(language) = &row.language {
                let change =
                    json!({"accountId":id,"version":language.version,"locale":language.locale});
                self.save("language", id, &change, 0)?;
                self.save("outbox", &format!("language:{id}"), &change, 0)?;
            }
            for t in &row.terms {
                self.save("terms", &format!("{id}:{}", t.version), &json!(t), 0)?
            }
            for p in &row.providers {
                self.save(
                    "provider",
                    &format!("{}:{}", p.kind, p.value),
                    &json!(id),
                    0,
                )?;
                self.save(
                    "provider_link",
                    &sha(json!([p.provider, p.subject]).to_string()),
                    &json!({"accountId":id,"link":p}),
                    0,
                )?;
            }
        }
        if let Some(next) = &batch.next {
            self.save("progress", TARGET, &json!({"root":digest,"next":next}), 0)?;
        } else {
            self.store.remove("progress", TARGET)?;
            self.save("snapshot", TARGET, &json!(digest), 0)?;
        }
        Ok(rows.len())
    }
}
