//! Exercise production query builders through the same Sql boundary as the Worker.
use super::Plans;
use edaya_platform::{
    domain::{DirectoryQuery, OrganizationFilter, support},
    ports::{Cases, Monitoring, Tenants},
};
use edaya_school::{
    domain::{
        ActorId, ClassId, Kind, Profile, Result, SchoolId, SubjectId, YearId,
        access::authorization::StudentScope, communications::conversation, documents,
        imports::ImportKind, notifications::delivery::Filter, read_models::directory,
    },
    ports::{
        communications::Threads, documents::Documents, imports::Imports,
        notifications::InspectionStore, read_models::*,
    },
};
use edaya_sqlite::{Sql, Store, platform::PlatformStore};
use rusqlite::params_from_iter;
use serde_json::{Value, json};

struct Driver<'a>(&'a Plans);
impl Sql for Driver<'_> {
    fn execute(&self, _: &str, _: &[&str]) -> Result<()> {
        panic!("read builder wrote data")
    }
    fn documents(&self, sql: &str, args: &[&str]) -> Result<Vec<String>> {
        self.0.add("generated", sql);
        let mut stmt = self.0.db.prepare(sql).unwrap();
        let rows = stmt
            .query_map(params_from_iter(args), |row| row.get(0))
            .unwrap();
        Ok(rows.collect::<rusqlite::Result<_>>().unwrap())
    }
}

pub(super) fn run(school: &Plans, platform: &Plans) -> Result<()> {
    school
        .db
        .execute_batch(r#"INSERT INTO school(slot,doc) VALUES(1,'{"id":"eden"}');"#)
        .unwrap();
    let id = SchoolId::new("eden")?;
    let repo = Store::open(Driver(school), &id)?;
    let admin = PlatformStore::new(Driver(platform));
    let time = "2026-01-01T00:00:00Z";
    for mask in 0..256 {
        let has = |bit: u32| mask & (1 << bit) != 0;
        let filter = Filter {
            school_id: has(0).then(|| id.clone()),
            announcement_id: has(1).then(|| "a".into()),
            event_key: has(2).then(|| "e".into()),
            source_key: has(3).then(|| "s".into()),
            recipient_kind: has(4).then_some(Kind::Guardian),
            recipient_id: has(5).then_some(ActorId::new("r")?),
            from: has(6).then(|| time.parse().unwrap()),
            to: has(7).then(|| time.parse().unwrap()),
            ..Default::default()
        };
        repo.scan(&filter, 0, 25)?;
        admin.scan(&filter, 0, 25)?;
        let fields = |names: &[&str]| -> Value {
            names
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, key)| {
                    (
                        key.to_string(),
                        match *key {
                            "from" | "to" => json!(time),
                            "retryable" => json!(false),
                            _ => json!("a"),
                        },
                    )
                })
                .collect()
        };
        if mask < 128 {
            admin.diagnostics(
                &serde_json::from_value(fields(&[
                    "schoolId",
                    "kind",
                    "status",
                    "failureCode",
                    "retryable",
                    "from",
                    "to",
                ]))
                .unwrap(),
            )?;
        }
        if mask < 64 {
            admin.activity(
                &serde_json::from_value(fields(&[
                    "schoolId", "actorId", "action", "outcome", "from", "to",
                ]))
                .unwrap(),
            )?;
            repo.projections(&documents::Query {
                student_id: has(0).then_some(edaya_school::domain::StudentId::new("s")?),
                academic_year_id: has(1).then_some(YearId::new("y")?),
                class_group_id: has(2).then_some(ClassId::new("c")?),
                template_key: has(3).then(|| "t".into()),
                source_id: has(4).then(|| "s".into()),
                status: has(5).then(|| "ready".into()),
            })?;
        }
        if mask < 8 {
            let search = has(1).then(|| "name".to_string());
            let filter = support::Filter {
                limit: None,
                offset: 0,
                search: search.clone(),
                unresolved: Some(has(2)),
            };
            let scope = has(0).then_some(&id);
            admin.tickets(scope, &filter)?;
            admin.grants(
                scope,
                &support::Filter {
                    unresolved: None,
                    ..filter
                },
            )?;
            for active in [None, Some(true), Some(false)] {
                for organization in [
                    OrganizationFilter::Any,
                    OrganizationFilter::Unassigned,
                    OrganizationFilter::Assigned("o".into()),
                ] {
                    admin.directory(&DirectoryQuery {
                        limit: 25,
                        offset: 0,
                        search: search.clone(),
                        organization,
                        active,
                        id: scope.cloned(),
                    })?;
                }
            }
        }
    }
    billing(&repo)?;
    imports(&repo)?;
    directories(&repo)?;
    records(&repo)?;
    incident_pages(&repo)?;
    threads(&repo)
}

fn billing(repo: &Store<Driver<'_>>) -> Result<()> {
    use edaya_school::ports::finance::Finance;
    let scope = vec![(YearId::new("y")?, all())];
    let at = "2026-09-01T00:00:00Z".parse().unwrap();
    repo.other_currency(&scope, "USD")?;
    for sort in ["paymentDate", "amount", "student", "status"] {
        for mut filter in [
            json!({}),
            json!({"studentId":"s"}),
            json!({"paymentId":"id"}),
            json!({"classGroupId":"a","status":"recorded","search":"é","direction":"asc"}),
        ] {
            filter["schoolId"] = json!("eden");
            filter["academicYearId"] = json!("y");
            filter["sort"] = json!(sort);
            repo.payment_page(&scope, &serde_json::from_value(filter).unwrap())?;
        }
    }
    for sort in [
        "dueDate",
        "student",
        "status",
        "label",
        "net",
        "applied",
        "remaining",
    ] {
        for mut filter in [
            json!({}),
            json!({"studentId":"s", "due":"outstanding"}),
            json!({"chargeId":"id","due":"overdue"}),
            json!({"classGroupId":"a","status":"pending","feeId":"fee",
                "dueFrom":"2026-01-01","dueTo":"2026-10-01","search":"é","direction":"asc"}),
        ] {
            filter["schoolId"] = json!("eden");
            filter["academicYearId"] = json!("y");
            filter["sort"] = json!(sort);
            let q = serde_json::from_value(filter).unwrap();
            repo.billing_page(&scope, &q, at)?;
            if q.due.as_deref() == Some("overdue") {
                repo.billing_page(&scope, &q, "2026-09-01T00:00:00.000001Z".parse().unwrap())?;
            }
        }
    }
    Ok(())
}

fn imports(repo: &Store<Driver<'_>>) -> Result<()> {
    use ImportKind::*;
    let y = YearId::new("y")?;
    for k in [
        AcademicDisciplines,
        PlacementStatuses,
        Classes,
        Subjects,
        Students,
        Guardians,
        Teachers,
        Staff,
        GuardianRelationships,
        ClassOfferings,
        TeacherAssignments,
        Chapters,
        Billing,
        Payments,
    ] {
        repo.import_records(k.name(), &y)?;
        repo.import_page(k, &y, None, 10)?;
        repo.import_page(k, &y, Some("after"), 10)?;
        repo.import_targets(k, &y, &["id"])?;
    }
    for key in [
        "gradeLevels",
        "subjectCategories",
        "catalogServices",
        "studentYearAccounts",
        "studentCharges",
        "studentAcademicYearProfiles",
        "teacherAcademicYearProfiles",
        "enrollments",
    ] {
        repo.import_records(key, &y)?;
    }
    for key in [
        "studentAcademicYearProfiles",
        "teacherAcademicYearProfiles",
        "enrollments",
    ] {
        repo.import_person_records(key, &y, &["p"])?;
    }
    Ok(())
}

fn all() -> StudentScope {
    StudentScope {
        all: true,
        ids: vec![],
        classes: vec![],
    }
}
fn selection() -> Selection {
    Selection {
        guardian: None,
        scope: all(),
        enrollment_scopes: vec![],
    }
}
fn directories(repo: &Store<Driver<'_>>) -> Result<()> {
    use directory::{Direction, GuardianSort, Sort};
    let access = Visibility {
        students: all(),
        guardians: all(),
        classes: vec![],
        year: YearId::new("y")?,
        attendance: vec![],
        enrollments: vec![],
        grades: vec![],
    };
    for desc in [false, true] {
        let direction = || {
            if desc {
                Direction::Desc
            } else {
                Direction::Asc
            }
        };
        for class in [None, Some(ClassId::new("c")?)] {
            for sort in [
                Sort::Roster,
                Sort::Name,
                Sort::Status,
                Sort::Class,
                Sort::Average,
                Sort::Attendance,
            ] {
                let q = directory::Query {
                    sort,
                    sort_dir: direction(),
                    class_group_id: class.clone(),
                    ..Default::default()
                };
                repo.student_page(&q, &access)?;
                repo.class_members(&q, &access)?;
            }
        }
        for sort in [
            GuardianSort::Roster,
            GuardianSort::Name,
            GuardianSort::Phone,
            GuardianSort::Relation,
            GuardianSort::Students,
        ] {
            let q = directory::Guardians {
                sort,
                sort_dir: direction(),
                ..Default::default()
            };
            repo.guardian_page(&q, &selection(), Some(&selection()))?;
        }
    }
    Ok(())
}

// Exercise the HTTP allowlist without exposing private HTTP helpers as API.
const INVALID: edaya_school::domain::Error =
    edaya_school::domain::Error::Invalid("Invalid record selection");
#[path = "../../../../crates/adapters/http/src/handlers/read_models/records/fields.rs"]
mod fields;

fn field_names() -> std::collections::BTreeSet<String> {
    use syn::visit::Visit;
    #[derive(Default)]
    struct Names(std::collections::BTreeSet<String>);
    impl Visit<'_> for Names {
        fn visit_lit_str(&mut self, lit: &syn::LitStr) {
            self.0.insert(lit.value());
        }
    }
    let mut names = Names::default();
    let source =
        include_str!("../../../../crates/adapters/http/src/handlers/read_models/records/fields.rs");
    names.visit_file(&syn::parse_file(source).unwrap());
    names.0
}

fn records(repo: &Store<Driver<'_>>) -> Result<()> {
    use Collection::*;
    use Comparison::*;
    use Condition::*;
    let candidates = field_names();
    for collection in [
        Invitations,
        Guardians,
        Links,
        Students,
        Enrollments,
        Marks,
        Sheets,
    ] {
        let names: Vec<_> = candidates
            .iter()
            .filter_map(|key| fields::field(key, collection).ok())
            .collect();
        assert!(names.contains(&"id"));
        // Cover every legal key separately. Nested Boolean combinations are
        // unbounded, so exercise operator composition below as a separate case.
        for key in names {
            for (count, desc) in [(true, false), (false, false), (false, true)] {
                let filter = if count {
                    Compare(key, Equal, "a".into())
                } else {
                    All(vec![])
                };
                repo.records(
                    collection,
                    selection(),
                    Query {
                        filter,
                        count,
                        order: vec![(key, desc)],
                        limit: 25,
                        offset: 0,
                    },
                )?;
            }
        }
        for count in [true, false] {
            for filter in [
                All(vec![]),
                Compare("id", Equal, "id".into()),
                In("id", vec!["id".into()]),
                All(vec![
                    Exists("id"),
                    Not(Box::new(Flag("active", false))),
                    Any(vec![
                        Compare("status", NotEqual, "s".into()),
                        Compare("classGroupId", Greater, "c".into()),
                        Compare("studentId", Less, "s".into()),
                        Compare("sheetId", AtLeast, "a".into()),
                        Compare("guardianId", AtMost, "b".into()),
                    ]),
                ]),
            ] {
                repo.records(
                    collection,
                    selection(),
                    Query {
                        filter,
                        count,
                        order: vec![("id", false)],
                        limit: 25,
                        offset: 0,
                    },
                )?;
            }
        }
    }
    Ok(())
}

fn threads(repo: &Store<Driver<'_>>) -> Result<()> {
    use conversation::{Order, Query, Scope};
    for (kind, school, review) in [
        (Kind::Guardian, false, false),
        (Kind::Teacher, false, false),
        (Kind::Staff, true, true),
        (Kind::Staff, true, false),
        (Kind::Staff, false, true),
        (Kind::Student, false, false),
    ] {
        let p = Profile {
            school_id: SchoolId::new("eden")?,
            subject_id: SubjectId::new("owner")?,
            actor_id: ActorId::new("a")?,
            kind,
            grants: vec![],
        };
        let scope = Scope {
            profile: &p,
            school,
            review,
            reply: false,
            now: "2026-01-01T00:00:00Z".parse().unwrap(),
        };
        repo.thread(&scope, "id")?;
        repo.thread_totals(&scope, &Query::default())?;
        for order in [Order::Latest, Order::OldestAwaiting] {
            repo.threads(
                &scope,
                &Query {
                    order,
                    ..Default::default()
                },
            )?;
        }
    }
    Ok(())
}

#[path = "../../../../crates/adapters/http/src/handlers/school_life/incidents/fields.rs"]
mod incident_fields;

fn incident_pages(repo: &Store<Driver<'_>>) -> Result<()> {
    use Condition::*;
    use edaya_school::ports::school_life::{IncidentEntity, Incidents};
    let classes = [ClassId::new("a")?];
    for entity in [
        IncidentEntity::Incidents,
        IncidentEntity::Involvements,
        IncidentEntity::Applied,
    ] {
        let run = |filter, order, count| {
            repo.incident_page(
                &classes,
                true,
                entity,
                Query {
                    filter,
                    order,
                    count,
                    limit: 1,
                    offset: 5,
                },
            )
        };
        for key in incident_fields::allowed(entity) {
            run(Compare(key, Comparison::Equal, "a".into()), vec![], true)?;
            for desc in [true, false] {
                run(All(vec![]), vec![(key, desc)], false)?;
            }
        }
        for count in [false, true] {
            if entity == IncidentEntity::Incidents {
                for text in ["école", "ΟΣ", "àáâãäåæçèéêëìíîï"] {
                    run(Contains("title", text.into()), vec![], count)?;
                }
            }
            run(All(vec![]), vec![], count)?;
            run(
                All(vec![
                    Exists("id"),
                    Compare("id", Comparison::Equal, "id".into()),
                ]),
                vec![],
                count,
            )?;
            run(
                Not(Box::new(All(vec![
                    Exists("id"),
                    In("id", vec!["id".into()]),
                ]))),
                vec![],
                count,
            )?;
        }
    }
    Ok(())
}
