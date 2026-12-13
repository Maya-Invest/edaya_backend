use super::{Cost, Meter, school};
use edaya_school::{
    domain::{Result, SchoolId, StudentId, YearId, documents::Query},
    ports::documents::{Documents, Files},
};
use edaya_sqlite::Store;

#[test]
fn document_queries_skip_unrelated_history() -> Result<()> {
    let db = school();
    db.execute_batch(include_str!("documents.sql")).unwrap();
    let cost = Cost::default();
    let repo = Store::open(Meter(&db, &cost), &SchoolId::new("eden")?)?;
    cost.take("open");
    let student = StudentId::new("s001")?;
    let year = YearId::new("y")?;
    let page = repo.family_papers(&student, &year, "d4030", 31)?;
    assert_eq!(page.len(), 31);
    assert_eq!(page[0].id, "d4031");
    assert_eq!(page[30].id, "d4061");
    let papers = cost.take("family paper page").1;

    let q = Query {
        student_id: Some(student.clone()),
        academic_year_id: Some(year),
        template_key: None,
        class_group_id: None,
        source_id: None,
        status: Some("ready".into()),
    };
    let rows = repo.projections(&q)?;
    assert_eq!(rows.len(), 64);
    assert!(rows.iter().all(|r| q.includes(r)));
    let history = cost.take("student issuance history").1;
    let unfiltered = Query {
        student_id: None,
        academic_year_id: None,
        template_key: None,
        class_group_id: None,
        source_id: None,
        status: None,
    };
    for filter in [
        Query {
            template_key: Some("absent".into()),
            ..unfiltered.clone()
        },
        Query {
            academic_year_id: Some(YearId::new("other")?),
            ..unfiltered.clone()
        },
        Query {
            class_group_id: Some(edaya_school::domain::ClassId::new("other")?),
            ..unfiltered
        },
    ] {
        assert!(repo.projections(&filter)?.is_empty());
        let steps = cost.take("selective document history").1;
        assert!(steps < 250, "history {steps}");
    }

    let prior = repo.latest_ready("schooling-certificate.v1", "es001")?;
    assert_eq!(prior.unwrap().id, "d4064");
    let replacement = cost.take("latest ready issuance").1;

    let now = "2026-01-07T00:00:00Z".parse().unwrap();
    assert!(repo.next_job(now)?.is_none());
    let idle = cost.take("idle render queue").1;
    db.execute_batch("UPDATE documents SET doc=json_set(doc,'$.lease','2026-01-07T01:00:00+01:00') WHERE id='d1999';
        UPDATE documents SET doc=json_set(doc,'$.projection.status','requested') WHERE id='d2000';").unwrap();
    assert_eq!(repo.next_job(now)?.unwrap().projection.id, "d1999");
    let lease = cost.take("oldest eligible render").1;
    db.execute_batch(
        "UPDATE documents SET doc=json_set(doc,'$.projection.status','requested','$.lease',NULL)
        WHERE state='rendering';",
    )
    .unwrap();
    assert_eq!(repo.next_job(now)?.unwrap().projection.id, "d0001");
    let backlog = cost.take("requested backlog").1;

    let files = repo.attachments(&[
        "d4003".into(),
        "d4002".into(),
        "d4001".into(),
        "d4003".into(),
    ])?;
    assert_eq!(
        files.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(),
        ["d4001", "d4003"]
    );
    let attachments = cost.take("selected attachments").1;
    let photos = repo.photos(Some(&student))?;
    assert_eq!(photos.len(), 1);
    assert_eq!(photos[0].id, "d4001");
    let portraits = cost.take("student photo history").1;
    let other = StudentId::new("s002")?;
    assert!(repo.pending_photo(&other)?.is_none());
    assert_eq!(repo.latest_review(&other)?.unwrap().id, "d4000");
    assert_eq!(
        repo.photo_for_attachment(&other, "d0002")?.unwrap().id,
        "d0002"
    );
    let decisions = cost.take("three photo decisions").1;
    assert!(decisions < 300, "photo decisions {decisions}");
    assert!(backlog < 300, "requested backlog {backlog}");
    assert!(papers < 1500 && history < 3000 && replacement < 200);
    assert!(idle < 300 && lease < 300);
    assert!(attachments < 300 && portraits < 150);
    Ok(())
}

#[test]
fn a_fifty_document_bundle_reads_each_class_once() -> Result<()> {
    use edaya_school::{
        domain::{
            ActorId, Assurance, Grant, Kind, Principal, Profile, Scope, SubjectId,
            access::authorization::Actor,
        },
        services::{Session, documents::bundle},
    };
    let db = school();
    db.execute_batch(include_str!("documents.sql")).unwrap();
    db.execute_batch("
        UPDATE classes SET doc=json_set(doc,'$.schoolId','eden','$.gradeLevelId','g',
            '$.gradeOrder',1,'$.attendanceMode','daily') WHERE id='a';
        UPDATE documents SET doc=json_set(doc,'$.projection.artifactAttachmentId',id) WHERE id>='d4010';
        UPDATE attachments SET doc=json_set(doc,'$.ownerId',id,'$.purpose','document.issuance',
            '$.ownerKind','document_issuance') WHERE id>='d4010';
    ").unwrap();
    let school = SchoolId::new("eden")?;
    let principal = Principal {
        subject: SubjectId::new("owner")?,
        assurance: Assurance::Verified,
        teacher_scope: None,
    };
    let profile = Profile {
        school_id: school.clone(),
        actor_id: ActorId::new("guardian")?,
        subject_id: principal.subject.clone(),
        kind: Kind::Guardian,
        grants: vec![Grant {
            permission: "GUARDIAN_SELF_READ".into(),
            source: "relationship".into(),
            scopes: vec![Scope::Student {
                student_id: StudentId::new("s001")?,
            }],
            academic_year_id: None,
            starts_at: None,
            ends_at: None,
        }],
    };
    let actor = Actor::select(
        &principal,
        &school,
        profile,
        Some(YearId::new("y")?),
        "2026-01-06T00:00:00Z".parse().unwrap(),
    )?;
    let session = Session {
        actor,
        assurance: Assurance::Verified,
        teaching: None,
    };
    let cost = Cost::default();
    let repo = Store::open(Meter(&db, &cost), &school)?;
    cost.take("open");
    let ids = (4010..4060)
        .rev()
        .map(|i| format!("d{i}"))
        .collect::<Vec<_>>();
    let files = bundle(&repo, &session, &ids)?;
    assert_eq!(files.len(), ids.len());
    assert!(
        files
            .iter()
            .zip(&ids)
            .all(|(file, id)| file.owner_id == *id)
    );
    let (reads, steps) = cost.take("50-document bundle");
    assert_eq!(reads, 3, "projections, one class and attachments");
    assert!(steps < 5000, "bundle {steps}");
    Ok(())
}
