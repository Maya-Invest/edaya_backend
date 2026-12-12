#![forbid(unsafe_code)]
mod academic;
mod access;
mod assessments;
pub mod bearer;
mod catalog;
mod communications;
mod conversation;
mod corrections;
mod curriculum;
mod dashboard;
mod delivery;
mod documents;
mod feedback;
pub mod files;
mod finance;
mod grading;
pub mod imports;
mod incidents;
mod intake;
mod integration;
pub mod invitation;
pub mod link;
mod logbook;
pub mod messaging;
pub mod onboarding;
mod participation;
pub mod quick_code;
mod register;
mod reports;
mod results;
mod scheduling;
mod school_life;
mod staff;
pub mod support;
mod timetable;
use edaya_application::dashboard::Dashboard;
use edaya_application::directory::{self, Directory};
mod entities;
mod family;
use edaya_application::attendance;
use edaya_application::home;
use edaya_application::people::{self, Edit};
use edaya_application::profiles;
use edaya_application::shell::{self, StaffCatalog};
use edaya_application::teaching;
use edaya_application::{Selection, current_session, placement};
use edaya_domain::attendance::{Action, Occurrence};
use edaya_domain::*;
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize)]
pub struct SchoolRequest {
    pub policy: Option<Box<edaya_domain::platform::Effective>>,
    pub method: String,
    pub path: String,
    pub principal: Principal,
    pub school: SchoolId,
    pub year: Option<YearId>,
    pub kind: Option<Kind>,
    pub actor: Option<ActorId>,
    pub body: Value,
}

fn body<T: DeserializeOwned>(input: Value) -> Result<T> {
    serde_json::from_value(input).map_err(|_| Error::Invalid("Invalid request body"))
}
fn render(data: impl Serialize) -> Result<Value> {
    serde_json::to_value(data).map_err(|_| Error::Storage)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Roster {
    class_group_id: ClassId,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TeacherRoster {
    class_group_id: ClassId,
    academic_year_id: YearId,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RemoveGuardian {
    guardian_id: ActorId,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StudentStatus {
    student_id: StudentId,
    status: String,
}

pub trait SchoolStore:
    teaching::TeachingWrites
    + edaya_application::onboarding::Setup
    + edaya_application::academic::CalendarWrites
    + edaya_application::participation::Selections
    + Dashboard
    + Directory
    + profiles::ProfileReads
    + edaya_application::register::Register
    + edaya_application::grading::Grading
    + edaya_application::documents::Documents
    + edaya_application::finance::Finance
    + edaya_application::intake::Intake
    + edaya_application::scheduling::Scheduling
    + edaya_application::imports::Imports
    + edaya_application::access::Access
    + edaya_application::communications::Communications
    + edaya_application::feedback::Feedback
    + edaya_application::school_life::SchoolLife
    + edaya_application::delivery::Deliveries
    + edaya_application::notifications::Notifications
    + edaya_application::messaging::Devices
    + edaya_application::conversation::Threads
{
}
impl<
    T: teaching::TeachingWrites
        + edaya_application::onboarding::Setup
        + edaya_application::academic::CalendarWrites
        + edaya_application::participation::Selections
        + Dashboard
        + Directory
        + profiles::ProfileReads
        + edaya_application::register::Register
        + edaya_application::grading::Grading
        + edaya_application::documents::Documents
        + edaya_application::finance::Finance
        + edaya_application::intake::Intake
        + edaya_application::scheduling::Scheduling
        + edaya_application::imports::Imports
        + edaya_application::access::Access
        + edaya_application::communications::Communications
        + edaya_application::feedback::Feedback
        + edaya_application::school_life::SchoolLife
        + edaya_application::delivery::Deliveries
        + edaya_application::notifications::Notifications
        + edaya_application::messaging::Devices
        + edaya_application::conversation::Threads,
> SchoolStore for T
{
}
pub fn dispatch(repo: &impl SchoolStore, req: SchoolRequest, now: Instant) -> Result<Value> {
    with_delivery(repo, req, now, None, Default::default())
}
pub fn with_delivery(
    repo: &impl SchoolStore,
    req: SchoolRequest,
    now: Instant,
    secret: Option<&str>,
    methods: edaya_domain::communications::DeliveryMethods,
) -> Result<Value> {
    let write = req.method != "GET" && !req.path.starts_with("/core/queries/");
    let output = handle(repo, req, now, secret, methods)?;
    if write {
        edaya_application::notifications::materialize(repo, now)?;
    }
    Ok(output)
}
fn handle(
    repo: &impl SchoolStore,
    req: SchoolRequest,
    now: Instant,
    secret: Option<&str>,
    methods: edaya_domain::communications::DeliveryMethods,
) -> Result<Value> {
    let security = invitation::Security(secret);
    let issuer = edaya_application::link::Issuer {
        vault: &security,
        policy: req.policy.as_deref(),
        methods,
        now,
    };
    if req.method == "GET" && req.path == "/core/authorization/profiles" {
        return render(edaya_application::identities(repo, &req.principal, now)?);
    }
    let session = current_session(
        repo,
        &req.school,
        &req.principal,
        Selection {
            kind: req.kind,
            actor_id: req.actor,
            year: req.year,
        },
        now,
    )?;
    let actor = &session.actor;
    let profile = actor.profile();
    if let Some(policy) = &req.policy {
        if policy.school_id != profile.school_id {
            return Err(Error::Forbidden);
        }
        if req.method == "POST" && req.path == "/core/school-administration/capabilities" {
            if req.body != json!({}) {
                return Err(Error::Invalid("Invalid capabilities request"));
            }
            return render(policy);
        }
        if req.method == "POST" && req.path == "internal-school-manager" {
            return render(edaya_application::support::manager(repo, actor)?);
        }
        if !policy.active {
            return Err(Error::Suspended);
        }
        if let Some(id) = quick_code::path(&req.path) {
            let (id, issue) = quick_code::request(&req.method, id, req.body)?;
            return render(edaya_application::quick_code::prepare(
                repo, actor, policy, id, issue, now,
            )?);
        }
    }
    match (req.method.as_str(), req.path.as_str()) {
        (method, path) if access::accepts(method, path) => {
            access::handle(repo, &session, method, path, req.body, now)
        }
        (method, path) if communications::accepts(method, path) => {
            communications::handle(repo, &session, method, path, req.body, now, &issuer.methods)
        }
        ("POST", path)
            if path.starts_with("/core/imports/")
                || matches!(
                    path,
                    "internal-import-parsed" | "internal-import-authorization"
                ) =>
        {
            imports::handle(repo, &session, path, req.body, now)
        }
        (method, path) if scheduling::accepts(method, path) => {
            scheduling::handle(repo, &session, method, path, req.body, now)
        }
        (method, path) if curriculum::accepts(method, path) => {
            curriculum::handle(repo, &session, method, path, req.body, now)
        }
        (method, path) if intake::accepts(method, path) => {
            intake::handle(repo, &session, method, path, req.body, now)
        }
        (method, path) if finance::accepts(method, path) => {
            finance::handle(repo, &session, method, path, req.body, now)
        }
        (method, path) if feedback::accepts(method, path) => {
            feedback::handle(repo, &session, path, req.body, now)
        }
        (method, path) if school_life::accepts(method, path) => {
            school_life::handle(repo, &session, method, path, req.body, now)
        }
        (method, path) if documents::accepts(method, path) => {
            documents::handle(repo, &session, path, req.body, now)
        }
        (method, path) if files::accepts(method, path) => files::handle(
            repo,
            &session,
            method,
            path,
            req.body,
            req.policy
                .as_ref()
                .map_or(1_048_576, |v| v.profile_photo_max_bytes),
            now,
        ),
        (method, path) if participation::accepts(method, path) => {
            participation::handle(repo, &session, method, path, req.body, now)
        }
        (method, path) if grading::accepts(method, path) => {
            grading::handle(repo, &session, method, path, req.body, now)
        }
        (method, path) if reports::accepts(method, path) => {
            reports::handle(repo, &session, method, path, req.body, now)
        }
        (method, path) if results::accepts(method, path) => {
            results::handle(repo, &session, method, path, req.body, now)
        }
        (method, path) if assessments::accepts(method, path) => {
            assessments::handle(repo, &session, method, path, req.body, now)
        }
        (method, path) if incidents::accepts(method, path) => {
            incidents::handle(repo, &session, method, path, req.body, now)
        }
        ("POST", path) if corrections::accepts(path) => {
            corrections::handle(repo, &session, path, req.body, now)
        }
        (method, path) if logbook::accepts(method, path) => {
            logbook::handle(repo, &session, method, path, req.body, now)
        }
        ("POST", path) if academic::accepts(path) => {
            academic::handle(repo, &session, path, req.body, now)
        }
        (
            "POST",
            path @ ("/core/commands/send-account-invitation"
            | "/core/commands/link-actor-subject"
            | "/core/commands/resend-account-invitation"
            | "/core/commands/revoke-account-invitation"
            | "/core/queries/get-school-messaging-methods"
            | "/core/queries/get-invitation-phone-options"),
        ) => link::command(repo, &session, path, req.body, &issuer),
        (
            method,
            path @ ("/core/inbox/unread-conversations"
            | "/core/inbox/unresolved-count"
            | "/core/queries/list-conversation-recipients"
            | "/core/queries/list-teacher-guardian-recipients"
            | "/core/queries/list-conversations"
            | "/core/queries/get-conversation"
            | "/core/commands/mark-conversation-read"
            | "/core/commands/start-conversation"
            | "/core/commands/start-teacher-conversation"
            | "/core/commands/reply-conversation"
            | "/core/commands/resolve-conversation"),
        ) => conversation::handle(repo, &session, method, path, req.body, now),
        ("POST", "internal-preview-context") => {
            edaya_application::communications::settings(repo, actor)?;
            let q: edaya_domain::communications::PreviewInput = body(req.body)?;
            q.validate()?;
            let school = repo.school_info()?;
            Ok(json!({"input":q,"schoolName":school.name,"timeZone":school.time_zone}))
        }
        ("POST", "internal-messaging-scope") => {
            let account = edaya_application::messaging::account(actor)?;
            let settings = edaya_application::communications::Communications::templates(repo)?;
            render((account, issuer.methods.business_policy(&settings)))
        }
        ("POST", "/core/commands/register-push-device") => {
            let q: edaya_domain::messaging::Register = body(req.body)?;
            edaya_application::messaging::device(repo, actor, q.device, Some(q.token), now)?;
            Ok(json!({"message":"register-push-device completed"}))
        }
        ("POST", "/core/commands/unregister-push-device") => {
            edaya_application::messaging::device(repo, actor, body(req.body)?, None, now)?;
            Ok(json!({"message":"unregister-push-device completed"}))
        }
        ("POST", "/core/queries/list-notification-deliveries") => delivery::page(
            edaya_application::delivery::school_list(repo, actor, body(req.body)?)?,
        ),
        ("POST", "/core/queries/get-notification-delivery-inspection") => delivery::inspect(
            edaya_application::delivery::school_detail(repo, actor, body(req.body)?)?,
        ),
        ("POST", "/core/commands/mark-delivery-read") => render(edaya_application::delivery::read(
            repo,
            actor,
            body(req.body)?,
            now,
        )?),
        ("GET", "/core/inbox/deliveries") => {
            let (limit, after) = delivery::query(&req.body)?;
            delivery::inbox(edaya_application::delivery::inbox(
                repo, actor, limit, after,
            )?)
        }
        ("GET", "/core/authorization/permission-catalog") => {
            if profile.kind == Kind::Staff
                && shell::member(repo, actor, &profile.actor_id)?.account_kind != "human"
            {
                return Err(Error::Unauthorized);
            }
            permissions()
        }
        ("GET", "/core/authorization/effective-grants") => Ok(json!({
            "kind":profile.kind,"actorId":profile.actor_id,"schoolId":profile.school_id,
            "assuranceLevel":session.assurance,"grants":profile.grants
        })),
        ("POST", path) if path.starts_with("/core/onboarding/") => {
            onboarding::selected(repo, &session, &issuer, path, req.body)
        }
        ("GET", "/core/onboarding/account-status") => render(shell::onboarding(repo, actor)?),
        (
            "GET",
            "/core/directory/students"
            | "/core/directory/guardians"
            | "/core/directory/teachers"
            | "/core/directory/staff",
        ) => {
            let mut values = req.body;
            for field in ["offset", "limit"] {
                if let Some(n) = values.get_mut(field)
                    && let Some(v) = n.as_str()
                {
                    *n = json!(
                        v.parse::<u32>()
                            .map_err(|_| Error::Invalid("Invalid pagination"))?
                    )
                }
            }
            if req.path.ends_with("/staff") {
                staff::directory(repo, &session, values)
            } else if req.path.ends_with("/teachers") {
                let page = teaching::directory(repo, &session, body(values)?)?;
                Ok(
                    json!({"total":page.total,"teachers":page.teachers,"assignmentCounts":page.assignment_counts}),
                )
            } else if req.path.ends_with("/guardians") {
                let page = profiles::directory(repo, actor, body(values)?)?;
                Ok(
                    json!({"total":page.total,"guardiansRaw":page.guardians,"linksRaw":page.links,"studentsRaw":page.students,"enrollmentsRaw":page.enrollments}),
                )
            } else {
                render(directory::page(repo, actor, body(values)?)?)
            }
        }
        ("POST", "/core/queries/get-staff-profile") => staff::profile(repo, &session, req.body),
        (
            "POST",
            path @ ("/core/commands/register-staff-member"
            | "/core/commands/update-staff-member-status"
            | "/core/commands/update-staff-member-profile"
            | "/core/commands/remove-staff-member"
            | "/core/commands/assign-staff"
            | "/core/commands/assign-staff-to-class"
            | "/core/commands/assign-staff-to-class-subject"
            | "/core/commands/assign-staff-to-lesson-session"
            | "/core/commands/remove-staff-assignment"),
        ) => staff::command(repo, &session, path, req.body, &issuer, now),
        ("POST", "/core/queries/get-guardian-profile") => {
            let q: RemoveGuardian = body(req.body)?;
            let (guardian, links) = profiles::guardian(repo, actor, &q.guardian_id)?;
            Ok(json!({"guardian":guardian,"links":links}))
        }
        ("POST", "/core/queries/get-student-contacts") => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Contacts {
                student_id: StudentId,
            }
            let q: Contacts = body(req.body)?;
            let (links, guardians) = profiles::contacts(repo, actor, &q.student_id)?;
            Ok(json!({"links":links,"guardians":guardians}))
        }
        ("POST", "/core/queries/get-student-profile") => {
            let Some(p) = profiles::student(repo, actor, body(req.body)?)? else {
                return Ok(json!({"profile":null}));
            };
            let guardian = p
                .guardian
                .map(|g| json!({"firstName":g.first_name,"lastName":g.last_name}));
            let mut profile = json!({"student":p.student,"guardian":guardian,"average":p.average,"attendance":p.attendance,"classId":""});
            if let Some(e) = p.placement {
                profile["enrollmentId"] = json!(e.id);
                profile["classId"] = json!(e.class_group_id);
            }
            Ok(json!({"profile":profile}))
        }
        ("GET", "/core/directory/class-roster/member-ids") => {
            Ok(json!({"studentIds":directory::members(repo,actor,body(req.body)?)?}))
        }
        ("POST", "/core/queries/get-school-overview") => Ok(dashboard::response(
            edaya_application::dashboard::overview(repo, actor, body(req.body)?, now)?,
        )),
        ("POST", "/core/queries/get-academic-context") => {
            let q: catalog::SchoolQuery = body(req.body)?;
            let context = shell::academic(repo, actor, &q.school_id)?;
            Ok(json!({"school":context.school,"years":context.years,"periods":context.periods}))
        }
        ("POST", "/core/queries/get-app-shell-counts") => {
            let q: catalog::CountsQuery = body(req.body)?;
            Ok(catalog::counts(shell::counts(
                repo,
                actor,
                &q.school_id,
                &q.class_group_ids,
            )?))
        }
        ("POST", "/core/queries/get-staff-shell-supplement") => {
            let q: catalog::SchoolQuery = body(req.body)?;
            catalog::supplement(shell::supplement(repo, actor, &q.school_id)?)
        }
        ("GET", "/core/guardian/child-choices") => Ok(family::choices(
            edaya_application::family::choices(repo, actor)?,
            &profile.actor_id,
        )),
        ("GET", "/core/guardian/home/highlights") => {
            render(home::highlights(repo, actor, body(req.body)?, now)?.0)
        }
        ("POST", "/core/queries/get-guardian-home") => {
            let (highlights, events) = home::today(repo, actor, body(req.body)?, now)?;
            Ok(json!({"highlights":highlights,"events":events}))
        }
        (
            "POST",
            path @ ("/core/queries/get-teacher-timetable"
            | "/core/queries/get-class-group-timetable"
            | "/core/queries/get-student-session-history"
            | "/core/queries/get-teacher-session-history"
            | "/core/commands/cancel-lesson-session"
            | "/core/commands/reschedule-occurrence"
            | "/core/commands/update-lesson-session"),
        ) => timetable::handle(repo, &session, path, req.body, now),
        ("POST", "/core/queries/get-student-timetable") => {
            let mut raw = req.body;
            for key in ["startDate", "endDate"] {
                if let Some(value) = raw[key].as_str()
                    && let Ok(date) = value.parse::<Instant>()
                {
                    raw[key] = json!(date.date_naive());
                }
            }
            let range: edaya_domain::home::Schedule = body(raw)?;
            let mut output = json!({"studentId":range.student_id,"startDate":range.start_date,"endDate":range.end_date});
            output["events"] = render(home::timetable(repo, actor, range, now)?)?;
            Ok(output)
        }
        ("GET", "/core/students/history/attendance") => register::history(repo, &session, req.body),
        (
            "POST",
            path @ ("/core/commands/request-attendance-justification"
            | "/core/commands/review-attendance-justification"),
        ) => register::justify(repo, &session, path, req.body, now),
        (method, path)
            if profile.kind == Kind::Staff
                && (path.starts_with("/core/entities/attendance-records/")
                    || path.starts_with("/core/entities/attendance-sheets/")) =>
        {
            records::read(repo, &session, method, path, req.body)
        }
        ("POST", "/core/entities/attendance-records/list") if profile.kind == Kind::Teacher => {
            let query = req
                .body
                .as_object()
                .filter(|o| o.len() == 1)
                .ok_or(Error::Invalid("Lesson sheet required"))?;
            let filter = query
                .get("sheetId")
                .ok_or(Error::Invalid("Lesson sheet required"))?;
            let ids = match filter {
                Value::Object(ops) if ops.len() == 1 => ops
                    .get("$in")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .ok_or(Error::Invalid("Invalid sheet filter"))?,
                _ => std::slice::from_ref(filter),
            };
            if ids.len() > 500 {
                return Err(Error::Invalid("Too many sheets"));
            }
            let mut rows = vec![];
            let mut seen = std::collections::HashSet::new();
            for id in ids {
                let lesson = id
                    .as_str()
                    .and_then(|v| v.strip_prefix("lesson:"))
                    .ok_or(Error::Invalid("Lesson sheet required"))?;
                if !seen.insert(lesson) {
                    continue;
                }
                let occurrence = Occurrence::Lesson {
                    lesson_session_id: LessonId::new(lesson)?,
                };
                let records = attendance::teacher_records(repo, actor, &occurrence)?;
                rows.extend(corrections::records(repo, &session, &records)?);
            }
            Ok(Value::Array(rows))
        }
        ("POST", "/core/entities/attendance-records/list") => {
            family::records(repo, &session, req.body)
        }
        ("POST", "/core/entities/attendance-sheets/list") => {
            family::sheets(repo, &session, req.body)
        }
        ("POST", "/core/commands/register-teacher") => render(people::register_teacher(
            repo,
            actor,
            body(req.body)?,
            &issuer,
            now,
        )?),
        ("POST", "/core/commands/update-teacher-profile") => {
            render(teaching::edit(repo, actor, body(req.body)?)?)
        }
        ("POST", "/core/commands/update-teacher-self-profile") => {
            render(teaching::edit_self(repo, &session, body(req.body)?)?)
        }
        ("POST", "/core/commands/assign-teacher") => {
            let row = teaching::assign(repo, actor, body(req.body)?, now)?;
            catalog::teacher_assignments(repo, vec![row])?
                .pop()
                .ok_or(Error::Storage)
        }
        ("POST", "/core/commands/remove-teacher-assignment") => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct Remove {
                teacher_assignment_id: String,
            }
            let q: Remove = body(req.body)?;
            teaching::remove_assignment(repo, actor, &q.teacher_assignment_id)?;
            Ok(json!({"message":"remove-teacher-assignment completed"}))
        }
        ("POST", "/core/commands/update-teacher-status") => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct Change {
                teacher_id: ActorId,
                is_active: bool,
            }
            let q: Change = body(req.body)?;
            render(teaching::status(repo, actor, &q.teacher_id, q.is_active)?)
        }
        ("POST", "/core/commands/remove-teacher") => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct Remove {
                teacher_id: ActorId,
            }
            let q: Remove = body(req.body)?;
            teaching::remove(repo, actor, &q.teacher_id)?;
            Ok(json!({"message":"remove-teacher completed"}))
        }
        ("POST", "/core/commands/register-student") => {
            // The mobile client explicitly opts out of invitations. Keep
            // rejecting requests for an unsupported invitation side effect.
            let mut input = req.body;
            if let Some(fields) = input.as_object_mut()
                && fields.get("sendAccountInvitation") == Some(&Value::Bool(false))
            {
                fields.remove("sendAccountInvitation");
            }
            entities::dated(&mut input, &["birthDate", "enrollmentDate", "createdAt"])?;
            render(people::register_student(repo, actor, body(input)?, now)?)
        }
        ("POST", "/core/commands/register-guardian") => render(people::register_guardian(
            repo,
            actor,
            body(req.body)?,
            &issuer,
            now,
        )?),
        ("POST", "/core/commands/update-student-profile") => render(people::edit_student(
            repo,
            actor,
            Edit::Profile(body(req.body)?),
        )?),
        ("POST", "/core/commands/update-student-status") => {
            let input: StudentStatus = body(req.body)?;
            render(people::edit_student(
                repo,
                actor,
                Edit::Status(input.student_id, input.status),
            )?)
        }
        ("POST", "/core/commands/remove-guardian") => {
            let input: RemoveGuardian = body(req.body)?;
            people::remove_guardian(repo, actor, &input.guardian_id)?;
            Ok(json!({"message":"remove-guardian completed"}))
        }
        ("POST", "/core/commands/update-guardian-profile") => render(
            edaya_application::family::update(repo, actor, body(req.body)?)?,
        ),
        (
            "POST",
            "/core/commands/link-guardian-to-student"
            | "/core/commands/update-guardian-student-link",
        ) => render(edaya_application::family::link(
            repo,
            actor,
            body(req.body)?,
            req.path.ends_with("/link-guardian-to-student"),
            now,
        )?),
        ("POST", "/core/commands/save-attendance-draft") => render(attendance::change(
            repo,
            actor,
            Action::DraftSaved,
            body(req.body)?,
            now,
        )?),
        ("POST", "/core/commands/submit-attendance") => render(attendance::change(
            repo,
            actor,
            Action::Submitted,
            body(req.body)?,
            now,
        )?),
        ("POST", "/core/queries/get-attendance-call") => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct CallQuery {
                occurrence: Occurrence,
            }
            let q: CallQuery = body(req.body)?;
            let call = attendance::call(repo, actor, &q.occurrence, now)?;
            let sheet = call.sheet;
            let entries = if sheet.submitted() {
                call.records.iter().map(|r| &r.entry).collect::<Vec<_>>()
            } else {
                sheet.draft_entries.iter().collect()
            };
            Ok(
                json!({"key":sheet.id,"version":sheet.version,"submitted":sheet.submitted(),"entries":entries,
              "records":corrections::records(repo,&session,&call.records)?,"students":names(&call.students)}),
            )
        }
        ("GET", "/core/teacher/home/daily-attendance-status") => {
            let mut query = req.body;
            query["kind"] = json!("daily");
            Ok(json!({"submitted":attendance::status(repo,actor,&body(query)?,now)?}))
        }
        ("POST", "/core/queries/get-class-attendance-overview") => {
            let q: Roster = body(req.body)?;
            let (count, sheets) = attendance::overview(repo, actor, &q.class_group_id)?;
            let days = sheets
                .iter()
                .map(|s| json!({"id":s.id,"date":s.date.to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"recordedCount":s.draft_entries.len()}))
                .collect::<Vec<_>>();
            Ok(json!({"studentCount":count,"days":days}))
        }
        ("POST", "/core/queries/get-attendance-sheet-detail") => {
            #[derive(Deserialize)]
            struct Detail {
                #[serde(rename = "sheetId")]
                sheet_id: SheetId,
            }
            let q: Detail = body(req.body)?;
            let call = attendance::detail(repo, actor, &q.sheet_id)?;
            let marks = if call.sheet.submitted() {
                call.records.iter().map(|r|json!({"id":r.id,"studentId":r.entry.student_id,"status":r.entry.status})).collect::<Vec<_>>()
            } else {
                call.sheet
                    .draft_entries
                    .iter()
                    .map(|e| json!({"studentId":e.student_id,"status":e.status}))
                    .collect()
            };
            Ok(
                json!({"classGroupId":call.sheet.class_group_id,"date":call.sheet.date.to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"students":names(&call.students),"marks":marks}),
            )
        }
        ("POST", "/core/commands/enroll-student") => {
            let mut input = req.body;
            entities::dated(&mut input, &["enrolledAt", "createdAt"])?;
            let row = placement::enroll(repo, actor, body(input)?, now)?;
            edaya_application::finance::student_changed(
                repo,
                actor,
                &row.student_id,
                &row.academic_year_id,
                "enrollment_changed",
                now,
            )?;
            render(row)
        }
        ("POST", "/core/commands/close-enrollment") => {
            let row = placement::close(repo, actor, body(req.body)?, now)?;
            edaya_application::finance::student_changed(
                repo,
                actor,
                &row.student_id,
                &row.academic_year_id,
                "enrollment_changed",
                now,
            )?;
            render(row)
        }
        ("POST", "/core/commands/record-progression-decision") => {
            render(placement::decide(repo, actor, body(req.body)?, now)?)
        }
        ("POST", "/core/commands/transfer-student") => {
            let row = placement::transfer(repo, actor, body(req.body)?, now)?;
            edaya_application::finance::student_changed(
                repo,
                actor,
                &row.student_id,
                &row.academic_year_id,
                "enrollment_changed",
                now,
            )?;
            render(row)
        }
        ("POST", "/core/commands/graduate-student") => {
            let row = placement::graduate(repo, actor, body(req.body)?, now)?;
            edaya_application::finance::student_changed(
                repo,
                actor,
                &row.student_id,
                &row.academic_year_id,
                "enrollment_changed",
                now,
            )?;
            render(row)
        }
        ("POST", "/core/queries/get-student-placement-history") => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct History {
                student_id: StudentId,
            }
            let input: History = body(req.body)?;
            let (enrollments, classes) = placement::history(repo, actor, &input.student_id)?;
            Ok(
                json!({"enrollments":enrollments,"classes":classes.into_iter().map(|c|json!({"id":c.id,"name":c.name})).collect::<Vec<_>>()}),
            )
        }
        ("POST", "/core/commands/promote-student") => {
            let row = placement::promote(repo, actor, body(req.body)?, now)?;
            edaya_application::finance::student_changed(
                repo,
                actor,
                &row.student_id,
                &row.academic_year_id,
                "enrollment_changed",
                now,
            )?;
            render(row)
        }
        ("POST", "/core/queries/get-attendance-roster") => {
            let q: Roster = body(req.body)?;
            let (_, students) = placement::roster(repo, actor, &q.class_group_id, None)?;
            Ok(json!({"students":names(&students) }))
        }
        ("POST", "/core/queries/get-teacher-class-roster") => {
            let q: TeacherRoster = body(req.body)?;
            let (mode, students) =
                placement::roster(repo, actor, &q.class_group_id, Some(&q.academic_year_id))?;
            Ok(
                json!({"attendanceMode":mode,"students":students.iter().map(|s|{
                let mut student=json!({"id":s.id,"firstName":s.first_name,"lastName":s.last_name});
                if let Some(url)=&s.photo_url { student["photoUrl"]=json!(url); }
                student
            }).collect::<Vec<_>>() }),
            )
        }
        ("POST", "/core/queries/get-teacher-assignment-catalog") => {
            catalog::assignments(repo, &session, req.body)
        }
        (method, path)
            if path.starts_with("/core/entities/schools/")
                || path.starts_with("/core/entities/teachers/")
                || path.starts_with("/core/entities/teacher-assignments/")
                || path.starts_with("/core/entities/subjects/")
                || path.starts_with("/core/entities/class-subjects/")
                || path.starts_with("/core/entities/academic-years/")
                || path.starts_with("/core/entities/academic-periods/")
                || path.starts_with("/core/entities/period-definitions/")
                || path.starts_with("/core/entities/grade-levels/")
                || path.starts_with("/core/entities/class-groups/")
                || path.starts_with("/core/entities/message-deliveries/")
                || path.starts_with("/core/entities/document-issuances/")
                || path.starts_with("/core/entities/lesson-sessions/")
                || path.starts_with("/core/entities/staff-assignments/")
                || path.starts_with("/core/entities/staff-members/") =>
        {
            catalog::read(repo, &session, method, path, req.body)
        }
        (method, path)
            if path.starts_with("/core/entities/account-invitations/")
                || path.starts_with("/core/entities/students/")
                || path.starts_with("/core/entities/guardians/")
                || path.starts_with("/core/entities/guardian-links/")
                || path.starts_with("/core/entities/enrollments/") =>
        {
            records::read(repo, &session, method, path, req.body)
        }
        _ => Err(Error::Missing),
    }
}

pub fn response(result: Result<Value>) -> (u16, Value) {
    match result {
        Ok(data) => (200, data),
        Err(Error::Unauthorized) => (401, json!({"message":"Unauthorized"})),
        Err(Error::Suspended) => (
            403,
            json!({"code":"SCHOOL_SUSPENDED","message":"School access is suspended"}),
        ),
        Err(Error::Forbidden) => (
            403,
            json!({"message":"Operation is not permitted","code":"forbidden"}),
        ),
        Err(Error::Invalid(message)) => (400, json!({"message":message})),
        Err(Error::Missing) => (404, json!({"message":"Not found"})),
        Err(Error::DroppedSubjects(items)) => (
            409,
            json!({"code":"TRANSFER_OPTIONAL_CHOICES_ACKNOWLEDGMENT_REQUIRED","message":"Confirm the optional subjects unavailable in the destination class","details":{"unsupportedChoices":items}}),
        ),
        Err(Error::Conflict("PUBLIC_SCHOOL_REGISTRATION_DISABLED", message)) => {
            (503, json!({"message":message}))
        }
        Err(Error::Conflict(code, message)) => (409, json!({"code":code,"message":message})),
        Err(Error::Storage) => (500, json!({"message":"Internal server error occurred"})),
    }
}

fn names(rows: &[Student]) -> Vec<Value> {
    rows.iter()
        .map(|s| json!({"id":s.id,"firstName":s.first_name,"lastName":s.last_name}))
        .collect()
}
pub mod cache;
fn permissions() -> Result<Value> {
    serde_json::from_str(include_str!("../../../compatibility/permissions.json"))
        .map_err(|_| Error::Storage)
}
pub mod platform;
mod records;
