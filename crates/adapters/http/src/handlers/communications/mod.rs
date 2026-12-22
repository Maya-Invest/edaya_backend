//! Resolve communications paths once, after the router has authorized the session.
mod announcements;
mod conversation;
pub use conversation::AuthorizedThread;
mod settings;

use edaya_school::{
    domain::{Instant, Result, access::authorization::Actor, communications::DeliveryMethods},
    ports::communications::{Communications, Threads},
};
use serde_json::Value;

pub(crate) enum Route<'a> {
    Announcements(announcements::Action<'a>),
    Conversation(conversation::Action),
    Settings(settings::Action),
}

pub(crate) fn route<'a>(method: &'a str, path: &'a str) -> Option<Route<'a>> {
    use Route::*;
    use announcements::Action::*;
    use conversation::Action::*;
    use settings::Action::*;

    Some(match (method, path) {
        ("POST", "/core/commands/create-announcement") => Announcements(Create),
        ("POST", "/core/commands/update-announcement") => Announcements(Update),
        ("POST", "/core/commands/remove-announcement") => Announcements(Remove),
        ("POST", "/core/commands/remove-announcement-target") => Announcements(RemoveTarget),
        ("POST", "/core/commands/add-target") => Announcements(AddTarget),
        ("POST", "/core/commands/publish-announcement") => Announcements(Publish),
        ("POST", "/core/commands/archive-announcement") => Announcements(Archive),

        ("POST", "/core/commands/update-notification-contact") => Settings(Contact),
        ("POST", "/core/commands/update-school-notification-configuration") => Settings(Configure),
        ("POST", "/core/queries/get-school-notification-configuration") => Settings(Read),
        ("POST", "/core/queries/get-notification-template-preview") => Settings(Preview),
        ("POST", "internal-preview-context") => Settings(PreviewContext),

        ("GET", "/core/inbox/unread-conversations") => Conversation(Unread),
        ("GET", "/core/inbox/unresolved-count") => Conversation(Unresolved),
        ("POST", "/core/queries/list-conversation-recipients") => Conversation(Recipients),
        ("POST", "/core/queries/list-teacher-guardian-recipients") => Conversation(Guardians),
        ("POST", "/core/queries/list-conversations") => Conversation(List),
        ("POST", "/core/queries/get-conversation") => Conversation(Detail),
        ("POST", "/core/commands/mark-conversation-read") => Conversation(MarkRead),
        ("POST", "/core/commands/start-conversation") => Conversation(Start),
        ("POST", "/core/commands/start-teacher-conversation") => Conversation(StartTeacher),
        ("POST", "/core/commands/reply-conversation") => Conversation(Reply),
        ("POST", "/core/commands/resolve-conversation") => Conversation(Resolve),

        ("GET" | "POST", path) => {
            if let Some(key) = path.strip_prefix("/core/entities/announcements/") {
                Announcements(Catalog(method, key))
            } else {
                Announcements(Targets(
                    method,
                    path.strip_prefix("/core/entities/announcement-targets/")?,
                ))
            }
        }
        _ => return None,
    })
}

impl Route<'_> {
    pub(crate) fn handle(
        self,
        repo: &(impl Communications + Threads),
        actor: &Actor,
        input: Value,
        now: Instant,
        methods: &DeliveryMethods,
    ) -> Result<Value> {
        match self {
            Self::Announcements(action) => announcements::handle(repo, actor, action, input, now),
            Self::Conversation(action) => conversation::handle(repo, actor, action, input, now),
            Self::Settings(action) => settings::handle(repo, actor, action, input, now, methods),
        }
    }
}
