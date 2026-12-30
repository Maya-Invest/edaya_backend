//! Route order matters. Authorize the selected session before dispatching school operations.
use crate::{
    SchoolRequest, SchoolStore,
    handlers::{
        academics::{academic, curriculum},
        access::{self, permissions},
        assessments::{self, grading},
        communications, corrections, documents,
        enrollment::{participation, placement},
        feedback, finance, imports,
        notifications::{devices, inbox, inspection, messaging},
        onboarding::{link, setup as onboarding},
        people::{guardians, intake, staff, students, teachers},
        platform, read_models,
        reporting::{reports, results},
        school_life::{self, attendance, incidents, logbook, register},
        timetable::{self, generation, scheduling, student},
    },
    invitation, quick_code,
    response::render,
};
use edaya_school::{
    domain::{Instant, Result},
    services::{Session, read_models::shell},
};
use serde_json::Value;

pub fn dispatch(repo: &impl SchoolStore, req: SchoolRequest, now: Instant) -> Result<Value> {
    with_delivery(repo, req, now, None, Default::default())
}

pub fn with_delivery(
    repo: &impl SchoolStore,
    req: SchoolRequest,
    now: Instant,
    secret: Option<&str>,
    methods: edaya_school::domain::communications::DeliveryMethods,
) -> Result<Value> {
    if req.method == "GET" && req.path == "/core/authorization/profiles" {
        return render(edaya_school::services::identities(
            repo,
            &req.principal,
            now,
        )?);
    }
    let mut req = req;
    let body = std::mem::take(&mut req.body);
    let scope = req.scope(now)?;
    let policy = scope.policy;
    match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/core/school-administration/capabilities") => {
            return platform::school::capabilities(scope.capabilities(repo)?, body);
        }
        ("POST", "internal-school-manager") => return render(scope.manager(repo)?),
        _ => {}
    }
    let security = invitation::Security(secret);
    let issuer = edaya_school::services::onboarding::link::Issuer {
        vault: &security,
        policy: Some(policy),
        methods,
        now,
    };
    req.operation().execute(repo, scope, |session| {
        handle(repo, session, &req.method, &req.path, body, policy, &issuer)
    })
}

fn handle(
    repo: &impl SchoolStore,
    session: &Session,
    method: &str,
    path: &str,
    input: Value,
    policy: &edaya_platform::domain::Effective,
    issuer: &edaya_school::services::onboarding::link::Issuer<'_>,
) -> Result<Value> {
    let now = issuer.now;
    let actor = &session.actor;
    if let Some(id) = quick_code::path(path) {
        let (id, issue) = quick_code::request(method, id, input)?;
        return render(edaya_school::services::access::quick_code::prepare(
            repo, actor, policy, id, issue, now,
        )?);
    }
    if let Some(route) = communications::route(method, path) {
        return route.handle(repo, actor, input, now, &issuer.methods);
    }
    if let Some(route) = documents::route(method, path) {
        let max = policy.profile_photo_max_bytes;
        return route.handle(repo, session, input, max, now);
    }
    if let Some(route) = finance::billing::route(method, path) {
        return route.handle(repo, actor, input, now);
    }
    if let Some(route) = imports::route(method, path) {
        return route.handle(repo, session, input, now);
    }
    match (method, path) {
        ("POST", "/core/commands/enroll-student") => placement::enroll(repo, actor, input, now),
        ("POST", "/core/commands/close-enrollment") => placement::close(repo, actor, input, now),
        ("POST", "/core/commands/transfer-student") => placement::transfer(repo, actor, input, now),
        ("POST", "/core/commands/graduate-student") => placement::graduate(repo, actor, input, now),
        ("POST", "/core/commands/promote-student") => placement::promote(repo, actor, input, now),
        (method, path) if access::accepts(method, path) => {
            access::handle(repo, session, method, path, input, now)
        }
        (method, path) if generation::accepts(method, path) => {
            generation::handle(repo, actor, path, input, now)
        }
        (method, path) if scheduling::accepts(method, path) => {
            scheduling::handle(repo, session, method, path, input, now)
        }
        (method, path) if curriculum::accepts(method, path) => {
            curriculum::handle(repo, session, method, path, input, now)
        }
        (method, path) if intake::accepts(method, path) => {
            intake::handle(repo, session, method, path, input, now)
        }
        (method, path) if finance::accepts(method, path) => {
            finance::handle(repo, session, method, path, input, now)
        }
        (method, path) if feedback::accepts(method, path) => {
            feedback::handle(repo, session, path, input, now)
        }
        (method, path) if school_life::accepts(method, path) => {
            school_life::handle(repo, session, method, path, input, now)
        }
        (method, path) if participation::accepts(method, path) => {
            participation::handle(repo, session, method, path, input, now)
        }
        (method, path) if grading::accepts(method, path) => {
            grading::handle(repo, session, method, path, input, now)
        }
        (method, path) if reports::accepts(method, path) => {
            reports::handle(repo, session, method, path, input, now)
        }
        (method, path) if results::accepts(method, path) => {
            results::handle(repo, session, method, path, input, now)
        }
        (method, path) if assessments::accepts(method, path) => {
            assessments::handle(repo, session, method, path, input, now)
        }
        (method, path) if incidents::accepts(method, path) => {
            incidents::handle(repo, session, method, path, input, now)
        }
        ("POST", path) if corrections::accepts(path) => {
            corrections::handle(repo, session, path, input, now)
        }
        (method, path) if logbook::accepts(method, path) => {
            logbook::handle(repo, session, method, path, input, now)
        }
        ("POST", path) if academic::accepts(path) => {
            academic::handle(repo, session, path, input, now)
        }
        (
            "POST",
            path @ ("/core/commands/send-account-invitation"
            | "/core/commands/link-actor-subject"
            | "/core/commands/resend-account-invitation"
            | "/core/commands/revoke-account-invitation"
            | "/core/queries/get-school-messaging-methods"
            | "/core/queries/get-invitation-phone-options"),
        ) => link::command(repo, session, path, input, issuer),
        ("POST", "internal-messaging-scope") => messaging::scope(repo, actor, &issuer.methods),
        ("POST", "/core/commands/register-push-device") => {
            devices::register(repo, actor, input, now)
        }
        ("POST", "/core/commands/unregister-push-device") => {
            devices::unregister(repo, actor, input, now)
        }
        ("POST", "/core/queries/list-notification-deliveries") => {
            inspection::list(repo, actor, input)
        }
        ("POST", "/core/queries/get-notification-delivery-inspection") => {
            inspection::detail(repo, actor, input)
        }
        ("POST", "/core/commands/mark-delivery-read") => inbox::mark_read(repo, actor, input, now),
        ("GET", "/core/inbox/deliveries") => inbox::list(repo, actor, input),
        ("GET", "/core/authorization/permission-catalog") => permissions::catalog(repo, session),
        ("GET", "/core/authorization/effective-grants") => permissions::grants(session),
        ("POST", path) if path.starts_with("/core/onboarding/") => {
            onboarding::selected(repo, session, issuer, path, input)
        }
        ("GET", "/core/onboarding/account-status") => render(shell::onboarding(repo, actor)?),
        ("POST", "/core/queries/get-staff-profile") => staff::profile(repo, session, input),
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
        ) => staff::command(repo, session, path, input, issuer, now),
        (
            "POST",
            path @ ("/core/queries/get-teacher-timetable"
            | "/core/queries/get-class-group-timetable"
            | "/core/queries/get-student-session-history"
            | "/core/queries/get-teacher-session-history"
            | "/core/commands/cancel-lesson-session"
            | "/core/commands/reschedule-occurrence"
            | "/core/commands/update-lesson-session"),
        ) => timetable::handle(repo, session, path, input, now),
        ("POST", "/core/queries/get-student-timetable") => {
            student::schedule(repo, actor, input, now)
        }
        ("GET", "/core/students/history/attendance") => register::history(repo, session, input),
        (
            "POST",
            path @ ("/core/commands/request-attendance-justification"
            | "/core/commands/review-attendance-justification"),
        ) => register::justify(repo, session, path, input, now),
        ("POST", "/core/commands/register-teacher") => {
            teachers::register(repo, actor, input, issuer, now)
        }
        ("POST", "/core/commands/update-teacher-profile") => teachers::edit(repo, actor, input),
        ("POST", "/core/commands/update-teacher-self-profile") => {
            teachers::edit_self(repo, session, input)
        }
        ("POST", "/core/commands/assign-teacher") => teachers::assign(repo, actor, input, now),
        ("POST", "/core/commands/remove-teacher-assignment") => {
            teachers::remove_assignment(repo, actor, input)
        }
        ("POST", "/core/commands/update-teacher-status") => teachers::status(repo, actor, input),
        ("POST", "/core/commands/remove-teacher") => teachers::remove(repo, actor, input),
        ("POST", "/core/commands/register-student") => students::register(repo, actor, input, now),
        ("POST", "/core/commands/register-guardian") => {
            guardians::register(repo, actor, input, issuer, now)
        }
        ("POST", "/core/commands/update-student-profile") => students::edit(repo, actor, input),
        ("POST", "/core/commands/update-student-status") => students::status(repo, actor, input),
        ("POST", "/core/commands/remove-guardian") => guardians::remove(repo, actor, input),
        ("POST", "/core/commands/update-guardian-profile") => guardians::update(repo, actor, input),
        (
            "POST",
            "/core/commands/link-guardian-to-student"
            | "/core/commands/update-guardian-student-link",
        ) => guardians::link(repo, actor, path, input, now),
        ("POST", "/core/commands/save-attendance-draft") => {
            attendance::save_draft(repo, actor, input, now)
        }
        ("POST", "/core/commands/submit-attendance") => attendance::submit(repo, actor, input, now),
        ("POST", "/core/queries/get-attendance-call") => {
            attendance::call(repo, session, input, now)
        }
        ("GET", "/core/teacher/home/daily-attendance-status") => {
            attendance::daily(repo, actor, input, now)
        }
        ("POST", "/core/queries/get-class-attendance-overview") => {
            attendance::overview(repo, actor, input)
        }
        ("POST", "/core/queries/get-attendance-sheet-detail") => {
            attendance::detail(repo, actor, input)
        }
        ("POST", "/core/commands/record-progression-decision") => {
            placement::decide(repo, actor, input, now)
        }
        ("POST", "/core/queries/get-student-placement-history") => {
            placement::history(repo, actor, input)
        }
        ("POST", "/core/queries/get-attendance-roster") => attendance::roster(repo, actor, input),
        ("POST", "/core/queries/get-teacher-class-roster") => {
            attendance::teacher_roster(repo, actor, input)
        }
        (method, path) => read_models::handle(repo, session, method, path, input, now),
    }
}
