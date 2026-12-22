use super::*;
use edaya_school::services::imports as app;
use serde_json::json;
async fn dispatch(env: &Env, req: &SchoolRequest) -> Result<Response> {
    let stub = env
        .durable_object("SCHOOLS")?
        .get_by_name(&Key::School(req.school.as_str().to_owned()).name())?;
    internal(stub, serde_json::to_string(req)?).await
}
use super::remote::{Failure, Remote, checked, respond};
use domain::imports::{FileRevision, Parsed, Upload};
use edaya_application::imports::{self as flow, SaveFailure};
struct Imports<'a> {
    storage: files::Objects<'a>,
    req: SchoolRequest,
}
impl flow::TabularCodec for Imports<'_> {
    fn parse(&self, workbook: bool, data: &[u8]) -> domain::Result<Parsed> {
        serde_json::from_value(
            edaya_formats::parse(workbook, data).map_err(domain::imports::violation)?,
        )
        .map_err(|_| Error::Storage)
    }
}
impl flow::ImportProcessing for Imports<'_> {
    type Error = Failure;
    fn storage(&self) -> &impl edaya_application::files::BlobStorage {
        &self.storage
    }
    async fn authorize(&mut self, _: &Upload) -> Remote<String> {
        self.req.path = "internal-import-authorization".into();
        Ok(checked(dispatch(self.storage.0, &self.req).await?)?
            .json()
            .await?)
    }
    async fn save(
        &mut self,
        input: Upload,
        parsed: Parsed,
        digest: String,
        revision: &str,
    ) -> std::result::Result<FileRevision, SaveFailure<Failure>> {
        self.req.path = "internal-import-parsed".into();
        self.req.body =
            json!({"input":input,"revisionId":revision,"sha256":digest,"parsed":parsed});
        let response = dispatch(self.storage.0, &self.req)
            .await
            .map_err(|e| SaveFailure::Unknown(e.into()))?;
        let mut saved = checked(response).map_err(|e| match &e {
            Failure::Reply(r) if r.status_code() < 500 => SaveFailure::Rejected(e),
            _ => SaveFailure::Unknown(e),
        })?;
        saved
            .json()
            .await
            .map_err(|e| SaveFailure::Unknown(e.into()))
    }
}
async fn submit(env: &Env, mut req: SchoolRequest) -> Result<Response> {
    let (input, bytes) = match edaya_http::imports::decode_upload(&mut req.body) {
        Ok(v) => v,
        Err(e) => return reply(Err(e)),
    };
    let school = req.school.clone();
    let mut host = Imports {
        storage: files::Objects(env),
        req,
    };
    match flow::submit(&mut host, &school, input, bytes).await {
        Ok(file) => reply(Ok(serde_json::to_value(file)?)),
        Err(e) => respond(Err(e)),
    }
}
pub(super) async fn handle(env: &Env, req: SchoolRequest) -> Result<Response> {
    let result = match req.path.as_str() {
        "/core/imports/submit" => submit(env, req).await?,
        "/core/imports/template" | "/core/imports/export" | "/core/imports/report" => {
            let mut table = dispatch(env, &req).await?;
            if table.status_code() == 200 {
                reply(
                    edaya_formats::serialize(&table.json().await?)
                        .map_err(domain::imports::violation),
                )?
            } else {
                table
            }
        }
        _ => dispatch(env, &req).await?,
    };
    let headers = result.headers().clone();
    headers.set("Cache-Control", "private, no-store")?;
    headers.set("Vary", "Authorization")?;
    Ok(result.with_headers(headers))
}
pub(super) async fn advance(state: &State, env: &Env, id: &SchoolId) -> Result<()> {
    let result = flow::advance(
        async || {
            let school = id.clone();
            let failure = Rc::new(RefCell::new(None));
            let marker = failure.clone();
            let guard = Driver(state.storage().sql());
            let mut response = access::guarded(state, env, move |db| {
                marker.take();
                let store = Store::open(db, &school)?;
                let at = now();
                let issuer = edaya_school::services::onboarding::link::Issuer {
                    vault: &edaya_crypto::invitation::Security(None),
                    policy: None,
                    methods: Default::default(),
                    now: at,
                };
                let more = app::advance(&store, &issuer, at, |attempt| {
                    marker.replace(Some(attempt));
                })?;
                if more {
                    edaya_sqlite::partition::Partition::open(
                        &guard,
                        &Key::School(school.as_str().into()),
                    )?
                    .imported()?;
                }
                Ok(Value::Bool(more))
            })
            .await?;
            Ok::<_, worker::Error>(if response.status_code() != 200 {
                flow::Step::RolledBack(failure.take())
            } else if response.json::<bool>().await? {
                flow::Step::Applied
            } else {
                flow::Step::Idle
            })
        },
        async |attempt| {
            let school = id.clone();
            let recovery = transact(state, move |db| {
                app::failed(&Store::open(db, &school)?, attempt, now())?;
                Ok(Value::Null)
            })
            .await?;
            Ok(recovery.status_code() == 200)
        },
        now,
    )
    .await?;
    if let Some(delay) = result.delay_ms(now()) {
        wake_before(state, delay).await?;
    }
    Ok(())
}

pub(super) async fn cleanup(state: &State, env: &Env, school: &SchoolId) -> Result<()> {
    let db = Driver(state.storage().sql());
    let key = Key::School(school.as_str().into());
    let manifest =
        edaya_sqlite::partition::Partition::open(&db, &key).map_err(|_| dispatch::unavailable())?;
    flow::cleanup(
        school,
        || {
            manifest
                .reclaim_import(now().timestamp_millis())
                .map_err(|_| dispatch::unavailable())
        },
        async |path| files::delete(&env.bucket("FILES")?, &path).await,
        |revision| {
            manifest
                .reclaimed_import(revision)
                .map_err(|_| dispatch::unavailable())
        },
    )
    .await?;
    if let Some(due) = manifest
        .import_deadline()
        .map_err(|_| dispatch::unavailable())?
    {
        wake_before(state, (due - now().timestamp_millis()).max(1)).await?;
    }
    Ok(())
}
