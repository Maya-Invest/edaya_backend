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
        timetable::{self, scheduling, student},
    },
    invitation, quick_code,
    response::render,
};
use edaya_school::{
    domain::{Error, Instant, Result},
    services::{Selection, current_session, read_models::shell},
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
    let write = req.method != "GET" && !req.path.starts_with("/core/queries/");
    let output = handle(repo, req, now, secret, methods)?;
    if write {
        edaya_school::services::notifications::materialize(repo, now)?;
    }
    Ok(output)
}

pub(crate) fn selected_session(
    repo: &impl SchoolStore,
    req: &SchoolRequest,
    now: Instant,
) -> Result<edaya_school::services::Session> {
    let session = current_session(
        repo,
        &req.school,
        &req.principal,
        Selection {
            kind: req.kind,
            actor_id: req.actor.clone(),
            year: req.year.clone(),
        },
        now,
    )?;
    if req
        .policy
        .as_ref()
        .is_some_and(|p| p.school_id != session.actor.profile().school_id)
    {
        return Err(Error::Forbidden);
    }
    Ok(session)
}

fn handle(
    repo: &impl SchoolStore,
    req: SchoolRequest,
    now: Instant,
    secret: Option<&str>,
    methods: edaya_school::domain::communications::DeliveryMethods,
) -> Result<Value> {
    let security = invitation::Security(secret);
    let issuer = edaya_school::services::onboarding::link::Issuer {
        vault: &security,
        policy: req.policy.as_deref(),
        methods,
        now,
    };
    if req.method == "GET" && req.path == "/core/authorization/profiles" {
        return render(edaya_school::services::identities(
            repo,
            &req.principal,
            now,
        )?);
    }
    let session = selected_session(repo, &req, now)?;
    let actor = &session.actor;
    if let Some(policy) = &req.policy {
        // A suspended school can still read its policy and identify a manager for support.
        if req.method == "POST" && req.path == "/core/school-administration/capabilities" {
            return platform::school::capabilities(policy, req.body);
        }
        if req.method == "POST" && req.path == "internal-school-manager" {
            return platform::school::manager(repo, actor);
        }
        if !policy.active {
            return Err(Error::Suspended);
        }
        if let Some(id) = quick_code::path(&req.path) {
            let (id, issue) = quick_code::request(&req.method, id, req.body)?;
            return render(edaya_school::services::access::quick_code::prepare(
                repo, actor, policy, id, issue, now,
            )?);
        }
    }
    if let Some(route) = communications::route(&req.method, &req.path) {
        return route.handle(repo, actor, req.body, now, &issuer.methods);
    }
    if let Some(route) = documents::route(&req.method, &req.path) {
        let max = req
            .policy
            .as_ref()
            .map_or(1_048_576, |v| v.profile_photo_max_bytes);
        return route.handle(repo, &session, req.body, max, now);
    }
    if let Some(route) = imports::route(&req.method, &req.path) {
        return route.handle(repo, &session, req.body, now);
    }
    match (req.method.as_str(), req.path.as_str()) {
        (method, path) if access::accepts(method, path) => {
            access::handle(repo, &session, method, path, req.body, now)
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
        ("POST", "internal-messaging-scope") => messaging::scope(repo, actor, &issuer.methods),
        ("POST", "/core/commands/register-push-device") => {
            devices::register(repo, actor, req.body, now)
        }
        ("POST", "/core/commands/unregister-push-device") => {
            devices::unregister(repo, actor, req.body, now)
        }
        ("POST", "/core/queries/list-notification-deliveries") => {
            inspection::list(repo, actor, req.body)
        }
        ("POST", "/core/queries/get-notification-delivery-inspection") => {
            inspection::detail(repo, actor, req.body)
        }
        ("POST", "/core/commands/mark-delivery-read") => {
            inbox::mark_read(repo, actor, req.body, now)
        }
        ("GET", "/core/inbox/deliveries") => inbox::list(repo, actor, req.body),
        ("GET", "/core/authorization/permission-catalog") => permissions::catalog(repo, &session),
        ("GET", "/core/authorization/effective-grants") => permissions::grants(&session),
        ("POST", path) if path.starts_with("/core/onboarding/") => {
            onboarding::selected(repo, &session, &issuer, path, req.body)
        }
        ("GET", "/core/onboarding/account-status") => render(shell::onboarding(repo, actor)?),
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
            student::schedule(repo, actor, req.body, now)
        }
        ("GET", "/core/students/history/attendance") => register::history(repo, &session, req.body),
        (
            "POST",
            path @ ("/core/commands/request-attendance-justification"
            | "/core/commands/review-attendance-justification"),
        ) => register::justify(repo, &session, path, req.body, now),
        ("POST", "/core/commands/register-teacher") => {
            teachers::register(repo, actor, req.body, &issuer, now)
        }
        ("POST", "/core/commands/update-teacher-profile") => teachers::edit(repo, actor, req.body),
        ("POST", "/core/commands/update-teacher-self-profile") => {
            teachers::edit_self(repo, &session, req.body)
        }
        ("POST", "/core/commands/assign-teacher") => teachers::assign(repo, actor, req.body, now),
        ("POST", "/core/commands/remove-teacher-assignment") => {
            teachers::remove_assignment(repo, actor, req.body)
        }
        ("POST", "/core/commands/update-teacher-status") => teachers::status(repo, actor, req.body),
        ("POST", "/core/commands/remove-teacher") => teachers::remove(repo, actor, req.body),
        ("POST", "/core/commands/register-student") => {
            students::register(repo, actor, req.body, now)
        }
        ("POST", "/core/commands/register-guardian") => {
            guardians::register(repo, actor, req.body, &issuer, now)
        }
        ("POST", "/core/commands/update-student-profile") => students::edit(repo, actor, req.body),
        ("POST", "/core/commands/update-student-status") => students::status(repo, actor, req.body),
        ("POST", "/core/commands/remove-guardian") => guardians::remove(repo, actor, req.body),
        ("POST", "/core/commands/update-guardian-profile") => {
            guardians::update(repo, actor, req.body)
        }
        (
            "POST",
            "/core/commands/link-guardian-to-student"
            | "/core/commands/update-guardian-student-link",
        ) => guardians::link(repo, actor, &req.path, req.body, now),
        ("POST", "/core/commands/save-attendance-draft") => {
            attendance::save_draft(repo, actor, req.body, now)
        }
        ("POST", "/core/commands/submit-attendance") => {
            attendance::submit(repo, actor, req.body, now)
        }
        ("POST", "/core/queries/get-attendance-call") => {
            attendance::call(repo, &session, req.body, now)
        }
        ("GET", "/core/teacher/home/daily-attendance-status") => {
            attendance::daily(repo, actor, req.body, now)
        }
        ("POST", "/core/queries/get-class-attendance-overview") => {
            attendance::overview(repo, actor, req.body)
        }
        ("POST", "/core/queries/get-attendance-sheet-detail") => {
            attendance::detail(repo, actor, req.body)
        }
        ("POST", "/core/commands/enroll-student") => placement::enroll(repo, actor, req.body, now),
        ("POST", "/core/commands/close-enrollment") => placement::close(repo, actor, req.body, now),
        ("POST", "/core/commands/record-progression-decision") => {
            placement::decide(repo, actor, req.body, now)
        }
        ("POST", "/core/commands/transfer-student") => {
            placement::transfer(repo, actor, req.body, now)
        }
        ("POST", "/core/commands/graduate-student") => {
            placement::graduate(repo, actor, req.body, now)
        }
        ("POST", "/core/queries/get-student-placement-history") => {
            placement::history(repo, actor, req.body)
        }
        ("POST", "/core/commands/promote-student") => {
            placement::promote(repo, actor, req.body, now)
        }
        ("POST", "/core/queries/get-attendance-roster") => {
            attendance::roster(repo, actor, req.body)
        }
        ("POST", "/core/queries/get-teacher-class-roster") => {
            attendance::teacher_roster(repo, actor, req.body)
        }
        (method, path) => read_models::handle(repo, &session, method, path, req.body, now),
    }
}
