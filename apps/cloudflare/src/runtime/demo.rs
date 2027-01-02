//! Staging-only service binding. The public Worker never dispatches this URL.
//! The CLI supplies a pinned, contact-free recipe. The identity service
//! resolves account IDs. Nothing here creates credentials or sends mail.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use edaya_identity::services::crypto::sha;
use edaya_sqlite::demo::{Action, IDS, Plan};
use serde_json::json;

const ORIGIN: &str = "https://staging.api.edayaplus.com";
const RECIPE: &str = "bea72260b8ec9b9c6409d324bc0ea28ce977984c9f714a650874b53691b401b4";
const ROLES: [&str; 3] = ["staff", "teacher", "guardian"];

fn allowed(env: &Env, req: &Request) -> bool {
    !paused(env, "PAUSE_API")
        && req.method() == Method::Post
        && req
            .url()
            .is_ok_and(|url| url.as_str() == "https://edaya.internal/demo")
        && [
            "EDAYA_PUBLIC_ORIGIN",
            "API_ORIGIN",
            "EDAYA_ISSUER",
            "EDAYA_AUDIENCE",
        ]
        .iter()
        .all(|key| var(env, key).is_ok_and(|s| s == ORIGIN))
        && var(env, "R2_BUCKET_NAME").is_ok_and(|s| s == "edaya-staging")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    action: Action,
    emails: [String; 3],
    dataset: String,
}

#[derive(Deserialize)]
struct Recipe {
    schools: [Value; 2],
    tenants: [edaya_platform::domain::Tenant; 2],
    portrait: String,
}

#[derive(Deserialize)]
struct SchoolCommand {
    plan: Plan,
    school: edaya_sqlite::InitialSchool,
    preflight: bool,
}

pub(super) async fn school(object: &School, mut req: Request) -> Result<Response> {
    if !allowed(&object.env, &req) {
        return reply(Err(Error::Forbidden));
    }
    let SchoolCommand {
        plan,
        school,
        preflight,
    } = serde_json::from_str(&req.text().await?)?;
    if object.state.id().name().as_deref()
        != Some(
            Key::School(school.school.id.as_str().to_owned())
                .name()
                .as_str(),
        )
        || plan.recipe != RECIPE
    {
        return reply(Err(Error::Forbidden));
    }
    let id = school.school.id.clone();
    let response = access::guarded(&object.state, &object.env, move |db| {
        let value = plan.school(&db, &school, preflight)?;
        if !preflight {
            edaya_sqlite::partition::Partition::open(&db, &Key::School(id.as_str().into()))?
                .imported()?;
        }
        Ok(value)
    })
    .await?;
    Ok(response)
}

pub(super) async fn run(object: &Platform, mut req: Request) -> Result<Response> {
    if !allowed(&object.env, &req) {
        return reply(Err(Error::Forbidden));
    }
    let Ok(command) = req.json::<Command>().await else {
        return reply(Err(Error::Invalid("Invalid demo command")));
    };
    if sha(&command.dataset) != RECIPE {
        return reply(Err(Error::Conflict(
            "demo_recipe_changed",
            "Use the deployed revision".into(),
        )));
    }
    if object.seeding.replace(true) {
        return reply(Err(Error::Conflict("demo_busy", "Retry later".into())));
    }
    let result = apply(object, command).await;
    object.seeding.set(false);
    result
}

async fn apply(object: &Platform, command: Command) -> Result<Response> {
    let env = &object.env;
    let mut subjects = [String::new(), String::new(), String::new()];
    for (i, email) in command.emails.iter().enumerate() {
        let lookup = edaya_identity::services::Call {
            action: "inspect".into(),
            body: json!({"email":email}),
            ..Default::default()
        };
        let Ok(account) = identity::call(env, &lookup).await else {
            return reply(Err(Error::Storage));
        };
        let Some(subject) = account.body["subjectId"]
            .as_str()
            .filter(|_| account.body["status"] == "active")
        else {
            return reply(Err(Error::Conflict(
                "demo_account_missing",
                format!("Register and verify the {} email first", ROLES[i]),
            )));
        };
        if subjects[..i].iter().any(|v| v == subject) {
            return reply(Err(Error::Conflict(
                "demo_duplicate_account",
                "Use distinct accounts".into(),
            )));
        }
        subjects[i] = subject.into();
    }
    let action = command.action;
    let plan = Plan {
        action,
        recipe: RECIPE.into(),
        cohort: sha(serde_json::to_vec(&subjects)?),
    };
    let Recipe {
        mut schools,
        mut tenants,
        portrait,
    } = serde_json::from_str(&command.dataset)?;
    for (school, tenant) in schools.iter_mut().zip(&mut tenants) {
        tenant.owner_subject_id = Some(serde_json::from_value(json!(subjects[0]))?);
        school["school"]["ownerSubjectId"] = json!(subjects[0]);
        for list in ["staff", "guardians", "teachers", "profiles"] {
            if let Some(actors) = school.get_mut(list).and_then(Value::as_array_mut) {
                for actor in actors {
                    if let Some(index) = ROLES.iter().position(|role| actor["subjectId"] == *role) {
                        actor["subjectId"] = json!(subjects[index]);
                    }
                }
            }
        }
    }
    // Check all three stores before the first write. Publish the directory last.
    // An interrupted run can be resumed with the same command.
    let db = Driver(object.state.storage().sql());
    if let Err(error) = plan.platform(&db, &tenants, &subjects, true) {
        return reply(Err(error));
    }
    let mut results = vec![];
    for preflight in [true, false] {
        for (id, school) in IDS.iter().zip(&schools) {
            let stub = env
                .durable_object("SCHOOLS")?
                .get_by_name(&Key::School((*id).to_owned()).name())?;
            let body = json!({"plan":plan,"school":school,"preflight":preflight});
            let mut init = RequestInit::new();
            init.with_method(Method::Post)
                .with_body(Some(body.to_string().into()));
            let mut res = stub
                .fetch_with_request(Request::new_with_init(
                    "https://edaya.internal/demo",
                    &init,
                )?)
                .await?;
            if res.status_code() != 200 {
                return Ok(res);
            }
            let stats = res.json::<Value>().await?;
            if !preflight {
                results.push(stats);
            }
        }
    }
    let bucket = env.bucket("FILES")?;
    let bytes = STANDARD
        .decode(portrait)
        .map_err(|_| worker::Error::RustError("Invalid portrait".into()))?;
    let photos = schools[0]["history"]["studentPhotos"]
        .as_array()
        .ok_or_else(|| worker::Error::RustError("Missing portraits".into()))?;
    for photo in photos {
        let key = photo["storageKey"].as_str().unwrap_or_default();
        let Ok(physical) = crate::storage::key(key) else {
            return reply(Err(Error::Storage));
        };
        if !key.starts_with("sch-edaya-ci-cocody/accepted/portrait-") {
            return reply(Err(Error::Forbidden));
        }
        let matches = if let Some(obj) = bucket.get(physical).execute().await? {
            obj.size() == bytes.len() as u64
                && obj
                    .body()
                    .ok_or_else(|| worker::Error::RustError("Missing body".into()))?
                    .bytes()
                    .await?
                    == bytes
        } else {
            false
        };
        if !matches {
            if action == Action::Verify {
                return reply(Err(Error::Conflict(
                    "demo_portrait_missing",
                    "Run seed to repair portraits".into(),
                )));
            }
            if let Err(e) = files::store(&bucket, key, "image/jpeg".into(), bytes.clone()).await {
                return reply(Err(e));
            }
        }
    }
    let portraits = photos.len();
    access::guarded(&object.state,&object.env,move |db| {
        plan.platform(&db,&tenants,&subjects,false)?;
        Ok(json!({"target":"edaya-staging-api","action":action,"schools":results,"portraits":portraits}))
    }).await
}
