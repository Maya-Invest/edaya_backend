use super::{Cost, Meter, school};
use edaya_school::{
    domain::{
        ActorId, Kind, Profile, Result, SchoolId, SubjectId, YearId,
        communications::conversation::{Query, Scope},
        notifications::messaging::Account,
    },
    ports::communications::{Communications, Threads},
};
use edaya_sqlite::Store;
use rusqlite::Connection;

fn fixture() -> Connection {
    let db = school();
    db.execute_batch(r#"
        INSERT INTO school(slot,doc) VALUES(1,'{"id":"eden"}');
        INSERT INTO guardians(doc) SELECT json_object('id','g'||id,'subjectId','owner'||id,'hasAccess',1) FROM students;
        INSERT INTO guardian_links(doc) SELECT json_object('id','link'||id,'guardianId','g'||id,'studentId',id) FROM students;
        CREATE TEMP TABLE history AS
            WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<4000)
            SELECT n, '2026-01-01T12:00:00.000Z' AS stamp FROM seq;
        INSERT INTO conversations(search,doc)
            SELECT 'topic',json_object('id','c'||n,'schoolId','eden','destination','school',
              'guardianId',CASE WHEN n=1 THEN 'gs001' ELSE 'gs002' END,'studentId',CASE WHEN n=1 THEN 's001' ELSE 's002' END,
              'subject','Topic','schoolName','Eden','guardianName','Family','assignmentIds',json('[]'),
              'status','awaiting_guardian','version',1,'lastSequence',4000,'lastMessage','Message',
              'createdAt',stamp,'updatedAt',stamp,'awaitingSince',stamp) FROM history;
        INSERT INTO conversation_notes(search,doc)
            SELECT 'message', json_object('id','n'||n,'schoolId','eden','conversationId','c1','sequence',n,'authorKind','staff',
              'authorId','actor','authorSubjectId','owner','authorName','Staff','body','Message','createdAt',stamp) FROM history;
        INSERT INTO announcements(doc)
            SELECT json_object('id','a'||n,'schoolId','eden','status','published','title','News','content','Body',
                'priority','normal','createdAt',stamp) FROM history;
        INSERT INTO announcement_targets(doc)
            SELECT json_object('id','t'||n,'announcementId','a'||n,'targetKind',CASE WHEN n=1 THEN 'all_guardians' ELSE 'guardian' END,
                'targetId',CASE WHEN n>1 THEN 'gs002' END,'createdAt',stamp) FROM history;
    "#).unwrap();
    db
}

fn guardian() -> Result<Profile> {
    Ok(Profile {
        school_id: SchoolId::new("eden")?,
        subject_id: SubjectId::new("owners001")?,
        actor_id: ActorId::new("gs001")?,
        kind: Kind::Guardian,
        grants: vec![],
    })
}

#[test]
fn conversation_reads_seek_to_the_profile_thread_and_sequence() -> Result<()> {
    let db = fixture();
    let p = guardian()?;
    let cost = Cost::default();
    let repo = Store::open(Meter(&db, &cost), &p.school_id)?;
    let scope = Scope {
        profile: &p,
        now: "2026-02-01T00:00:00Z".parse().unwrap(),
        school: false,
        review: false,
        reply: false,
    };
    cost.take("open");
    let totals = repo.thread_totals(&scope, &Query::default())?;
    assert_eq!((totals.total, totals.unread, totals.unresolved), (1, 1, 1));
    let counts = cost.take("guardian totals");
    assert_eq!(repo.threads(&scope, &Query::default())?[0].thread.id, "c1");
    let page = cost.take("guardian page");
    assert!(repo.thread(&scope, "c1")?.unwrap().unread);
    let detail = cost.take("thread by ID");
    let notes = repo.notes("c1", Some(40), 20)?;
    assert_eq!((notes[0].sequence, notes[19].sequence), (20, 39));
    let history = cost.take("older messages");
    assert!(counts.1 < 2000 && page.1 < 2500 && detail.1 < 2000 && history.1 < 500);
    Ok(())
}

#[test]
fn announcements_limit_work_to_the_requested_audience() -> Result<()> {
    let db = fixture();
    let p = guardian()?;
    let cost = Cost::default();
    let repo = Store::open(Meter(&db, &cost), &p.school_id)?;
    let year = YearId::new("y")?;
    let at = "2026-02-01T00:00:00Z".parse().unwrap();
    let account = Account {
        kind: p.kind,
        subject_id: p.subject_id.clone(),
        profile_id: p.actor_id.clone(),
        school_id: p.school_id.clone(),
    };
    cost.take("open");
    assert_eq!(repo.targets(Some("a1"))?.len(), 1);
    let targets = cost.take("announcement targets");
    let recipients = repo.recipients_with_locales("a1", Some(&year), at)?;
    assert_eq!(recipients.len(), 300);
    let audience = cost.take("recipients with locales");
    let allowed = repo.is_recipient("a1", Some(&year), at, &account)?;
    assert!(allowed);
    let send = cost.take("recheck one recipient");
    let rows = repo.personal_targets(&p, Some(&year), at)?;
    assert_eq!(rows.len(), 1);
    let personal = cost.take("personal targets");
    let announcements = repo.announcements(Some(&[&rows[0].announcement_id]))?;
    assert_eq!(announcements.len(), 1);
    assert!(
        announcements
            .iter()
            .any(|n| n.id == rows[0].announcement_id)
    );
    let documents = cost.take("announcement documents");
    db.execute_batch(
        "INSERT INTO message_deliveries(doc)
         SELECT json_object('id', 'd'||n, 'schoolId', 'eden', 'subjectId', 'owner',
             'createdAt', stamp, 'announcementId', 'a'||n) FROM history",
    )
    .unwrap();
    assert!(!repo.has_messages("missing")?);
    let dependencies = cost.take("announcement dependency check");
    assert!(
        targets.1 < 300
            && audience.0 == 1
            && send.1 < 1500
            && personal.1 < 5000
            && documents.1 < 500
            && dependencies.1 < 300
    );
    Ok(())
}
