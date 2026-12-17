use super::*;
use edaya_application::invitations::{self, Found, Invitations};
use edaya_platform::domain::operators::accounts::Identifier;
use edaya_school::{
    domain::onboarding::{
        claims::Acceptance,
        link::{Inbox, Person, SessionInvite},
    },
    ports::onboarding::{Local, Vault},
    services::onboarding::link,
};
use edaya_sqlite::platform::PlatformStore;
use futures_executor::block_on;

struct Mailbox<'a> {
    directory: PlatformStore<FixtureSql<'a>>,
    tenant: &'a Database,
    user: Principal,
    contact: &'static str,
    now: Instant,
}
impl Invitations for Mailbox<'_> {
    type Error = Error;
    type Accepted = Person;
    async fn contacts(&self, p: &Principal) -> Result<Vec<Identifier>> {
        assert_eq!(p.subject, self.user.subject);
        Ok(vec![
            serde_json::from_value(json!({"kind":"email","value":self.contact})).unwrap(),
        ])
    }
    fn vault(&self) -> Result<impl Vault> {
        Ok(edaya_http::invitation::Security(Some("fixture-key")))
    }
    async fn locate(&self, contacts: Vec<String>, id: Option<&str>) -> Result<Vec<SchoolId>> {
        invitations::locate_active(&self.directory, || {
            self.directory.invitation_schools(&contacts, id, self.now)
        })
    }
    async fn list(&self, school: SchoolId, data: &Inbox) -> Result<Vec<SessionInvite>> {
        link::list(
            &Store::open(FixtureSql(self.tenant), &school)?,
            data,
            self.now,
        )
    }
    async fn accept(&self, school: SchoolId, data: &Inbox) -> Result<Person> {
        edaya_foundation::atomic(self.tenant, |tx| {
            let accepted = link::accept_guardian(
                &Store::open(FixtureSql(tx), &school)?,
                &self.user.subject,
                serde_json::from_value(json!(data)).unwrap(),
                self.now,
            )?;
            Ok(accepted)
        })
    }
}
impl Mailbox<'_> {
    fn run(&self, id: Option<&str>, kind: Option<Kind>) -> Result<Found<Person>> {
        let q = Inbox {
            id: id.map(str::to_owned),
            addresses: vec![],
            kind,
            selected: Some(SchoolId::new("eden")?),
            actor: Some(ActorId::new("staff-id")?),
        };
        block_on(invitations::inbox(self, &self.user, q))
    }
}

#[edaya_foundation::scenario]
fn guardian_inbox_rechecks_contact_and_subject_even_when_the_directory_is_stale() -> Result<()> {
    let db = school();
    db.execute_batch("UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner')")
        .unwrap();
    let platform = platform_db();
    let school = SchoolId::new("eden")?;
    let repo = Store::open(FixtureSql(&db), &school)?;
    let mut inbox = Mailbox {
        directory: PlatformStore::new(FixtureSql(&platform)),
        tenant: &db,
        user: Principal {
            subject: SubjectId::new("new-account")?,
            assurance: Assurance::Verified,
            teacher_scope: None,
        },
        contact: "SAM@example.test",
        now: "2026-09-01T08:30:00Z".parse().unwrap(),
    };
    for name in ["sam", "another"] {
        invitation_command(
            &db,
            &inbox.directory,
            &school,
            inbox.now,
            "register-guardian",
            json!({"id":name,"requestId":name,"schoolId":school,"firstName":name,"lastName":"Jones","email":format!("{name}@example.test")}),
        )?;
    }
    inbox
        .directory
        .publish_invites(&school, &repo.unpublished_invites()?)?;
    let Found::Page(page) = inbox.run(None, None)? else {
        panic!("missing inbox")
    };
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].invitee_name, "sam Jones");
    let id = page[0].id.as_str();
    let hidden = repo
        .latest(Kind::Guardian, &ActorId::new("another")?)?
        .unwrap();
    assert!(matches!(inbox.run(Some(&hidden.id), None)?, Found::Missing));
    assert!(matches!(
        inbox.run(Some(id), Some(Kind::Staff)),
        Err(Error::Conflict("SUBJECT_ALREADY_LINKED", _))
    ));
    for _ in 0..2 {
        let Found::Accepted(person) = inbox.run(Some(id), None)? else {
            panic!("missing invitation")
        };
        assert_eq!(person.subject(), Some(&inbox.user.subject));
    }
    assert!(matches!(inbox.run(None,None)?,Found::Page(rows) if rows.is_empty()));
    assert!(link::review(&repo, id, true, inbox.now)?.is_none());
    inbox.user.subject = SubjectId::new("competitor")?;
    assert!(matches!(
        inbox.run(Some(id), None),
        Err(Error::Conflict("INVITATION_ALREADY_ACCEPTED", _))
    ));
    assert_eq!(
        link::review(&repo, id, false, inbox.now)?
            .unwrap()
            .accepted_subject_id
            .unwrap()
            .as_str(),
        "new-account"
    );
    Ok(())
}

#[edaya_foundation::scenario]
fn staff_invitation_cannot_overwrite_an_existing_staff_binding() -> Result<()> {
    let db = school();
    db.execute_batch("UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner')")
        .unwrap();
    let platform = platform_db();
    let index = PlatformStore::new(FixtureSql(&platform));
    let school = SchoolId::new("eden")?;
    let repo = Store::open(FixtureSql(&db), &school)?;
    let now = "2026-09-01T08:30:00Z".parse().unwrap();
    invitation_command(
        &db,
        &index,
        &school,
        now,
        "register-staff-member",
        json!({"id":"secretary","requestId":"create","schoolId":school,"firstName":"May","lastName":"West","email":"may@example.test"}),
    )?;
    let id = repo
        .latest(Kind::Staff, &ActorId::new("secretary")?)?
        .unwrap()
        .id;
    let review = link::review(&repo, &id, false, now)?.unwrap();
    assert!(!review.privileged);
    assert_eq!(review.kind, "staff");
    let accept = |subject, version| {
        link::accept(
            &repo,
            Acceptance {
                id: id.clone(),
                request_id: "claim".into(),
                subject_id: SubjectId::new(subject)?,
                version,
            },
            now,
        )
    };
    assert!(matches!(accept("may", 2), Err(Error::Missing)));
    assert!(matches!(
        accept("owner", 1),
        Err(Error::Conflict("SUBJECT_ID_ALREADY_LINKED", _))
    ));
    assert!(link::review(&repo, &id, true, now)?.is_some());
    assert_eq!(accept("may", 1)?.subject().unwrap().as_str(), "may");
    assert!(link::review(&repo, &id, true, now)?.is_none());
    Ok(())
}
