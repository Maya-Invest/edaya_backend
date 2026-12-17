//! One behavioral contract. Only driver construction knows which host is running.
//! Each test starts with a fresh school and retains state across its own calls.
#[path = "common/account.rs"]
mod account;
#[path = "behavior/accounts.rs"]
mod accounts;
#[path = "behavior/admissions.rs"]
mod admissions;
#[path = "behavior/calendar.rs"]
mod calendar;
#[path = "behavior/fees.rs"]
mod fees;
#[path = "behavior/marks.rs"]
mod marks;
#[path = "behavior/native.rs"]
mod native;
#[path = "common/provision.rs"]
mod provision;
#[path = "behavior/uploads.rs"]
mod uploads;
#[path = "behavior/worker.rs"]
mod worker;

use Op::*;
use Role::*;
use serde_json::{Value, json};
use std::{env, fs, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Staff,
    Teacher,
    Guardian,
    NextYear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    InstallStructure,
    CreateFee,
    Subscribe,
    Withdraw,
    Charge,
    Adjust,
    Waive,
    VoidCharge,
    Configure,
    SelectCourse,
    CreateQuiz,
    EditQuiz,
    WriteMarks,
    WriteMark,
    Compliance,
    SubmitMarks,
    Reschedule,
    CancelLesson,
    EditLesson,
    TeacherHistory,
    StudentHistory,
    ClassSchedule,
    TeacherSchedule,
    CreateSignature,
    FinishSignature,
    ClearSignature,
    CreateAsset,
    FinishAsset,
    ClearAsset,
    InviteSchool,
    ChangeInvite,
    Invites,
    MailClaim,
    MailComplete,
    Review,
    Admit,
    Provision,
    SetActive,
    Enroll,
    Promote,
    Roster,
    Draft,
    Submit,
    Sheet,
    SetTeacher,
    RemoveAssignment,
    Pay,
    Refund,
    Balance,
    Start,
    ReplyTo,
    Thread,
    SaveResources,
    Resources,
    Reserve,
    Issue,
    Document,
    Batch,
}

#[derive(Debug, PartialEq, Eq)]
enum Failure {
    Conflict(String),
    Forbidden,
    Suspended,
    Invalid,
    Unavailable,
}
type Reply = Result<Value, Failure>;

type AccountAnswer = Result<edaya_identity::services::Output, String>;
trait Driver {
    fn upload(&mut self, grant: &Value, bytes: &[u8]);
    fn advance_identity(&mut self, ms: i64);
    fn account(&mut self, input: &edaya_identity::services::Call) -> AccountAnswer;
    fn call(&mut self, role: Role, op: Op, body: Value) -> Reply;
    fn concurrent_enrollments(&mut self, requests: [Value; 2]) -> [Reply; 2];
    fn restart(&mut self);
    fn lose_setup_reply(&mut self);
    fn fail_second_document(&mut self, enabled: bool);
}

struct School(Box<dyn Driver>);

fn scenario(test: impl FnOnce(&mut School) -> Value) {
    with_fixture(|_| {}, test)
}

fn with_fixture(prepare: impl FnOnce(&mut Value), test: impl FnOnce(&mut School) -> Value) {
    let mut schools: Vec<Value> =
        serde_json::from_str(include_str!("../../backend/fixtures/schools.json")).unwrap();
    let mut school = schools.remove(0);
    school["school"]["ownerSubjectId"] = json!("owner");
    school["school"]["financeCurrency"] = json!("XOF");
    prepare(&mut school);
    let platform: Value =
        serde_json::from_str(include_str!("../../backend/fixtures/platform.json")).unwrap();
    let driver: Box<dyn Driver> = match env::var("EDAYA_BEHAVIOR_DRIVER").as_deref() {
        Err(env::VarError::NotPresent) | Ok("native") => {
            Box::new(native::Sqlite::new(school, platform))
        }
        Ok("miniflare") => Box::new(worker::Worker::new(school, platform)),
        other => panic!("Unknown behavior driver {other:?}"),
    };
    let observed = test(&mut School(driver));
    // xtask compares stable business results as well as enforcing identical
    // test inventories. IDs and timestamps are checked within each scenario.
    if let Some(dir) = env::var_os("EDAYA_BEHAVIOR_REPORT") {
        let name = std::thread::current().name().unwrap().to_owned();
        fs::write(
            PathBuf::from(dir).join(format!("{name}.json")),
            serde_json::to_vec(&observed).unwrap(),
        )
        .unwrap();
    }
}

impl School {
    #[track_caller]
    fn as_role(&mut self, role: Role, op: Op, body: Value) -> Value {
        self.0
            .call(role, op, body)
            .unwrap_or_else(|e| panic!("{role:?} {op:?} failed: {e:?}"))
    }
    #[track_caller]
    fn ok(&mut self, op: Op, body: Value) -> Value {
        self.as_role(Staff, op, body)
    }
    #[track_caller]
    fn fails(&mut self, role: Role, op: Op, body: Value, expected: Failure) {
        assert_eq!(
            self.0.call(role, op, body),
            Err(expected),
            "{role:?} {op:?}"
        );
    }
    #[track_caller]
    fn conflict(&mut self, op: Op, body: Value, code: &str) {
        self.fails(Staff, op, body, Failure::Conflict(code.into()))
    }
    fn restart(&mut self) {
        self.0.restart()
    }
    fn enroll(&mut self) -> Value {
        let enrolled = self.ok(Enroll, enrollment("s1", "e1"));
        assert_eq!(enrolled["status"], "active");
        assert_eq!(enrolled["id"], "e1");
        enrolled
    }
    fn roster(&mut self, class: &str) -> Vec<Value> {
        self.ok(Roster, json!({"classGroupId":class}))["students"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].clone())
            .collect()
    }
    fn balance(&mut self, year: &str) -> i64 {
        self.ok(Balance, json!({"studentId":"s1","academicYearId":year}))["available"]["amount"]
            .as_i64()
            .unwrap()
    }
    fn thread(&mut self) -> Value {
        self.as_role(Guardian, Start, conversation())
    }
    fn active(&mut self, active: bool, revision: u32) {
        self.ok(
            SetActive,
            json!({
                "schoolId": "eden", "active": active, "revision": revision,
                "requestId": format!("030c8e6f-a630-48b9-a15d-{revision:012}"),
                "organizationId": "org", "reason": "Test a policy change"
            }),
        );
    }
}

fn enrollment(student: &str, id: &str) -> Value {
    json!({"id":id,"studentId":student,"classGroupId":"a","enrolledAt":"2026-09-01T00:00:00Z"})
}
fn attendance() -> Value {
    serde_json::from_str(include_str!("../fixtures/attendance.json")).unwrap()
}
fn payment() -> Value {
    json!({
        "academicYearId": "y1", "studentId": "s1", "id": "cash", "amount": 300,
        "method": "cash", "paymentDate": "2026-11-01T10:30:00.000Z", "reference": "RC001"
    })
}
fn refund_request(receipt: &Value, amount: i64) -> Value {
    json!({
        "accountId": receipt["accountId"], "id": "refund", "amount": amount,
        "method": "cash", "paymentDate": "2026-11-03T10:30:00.000Z"
    })
}
fn certificate(id: &str, request_id: &str) -> Value {
    json!({
        "id": id, "locale": "en", "requestId": request_id,
        "sourceId": "e1", "templateKey": "schooling-certificate.v1"
    })
}
fn conversation() -> Value {
    json!({
        "requestId": "84f81d75-2a84-45d1-89fa-3202a217c0b2", "destination": "teacher",
        "studentId": "s1", "teacherId": "teacher-id", "subject": "School trip", "body": "What time?"
    })
}
fn room(id: &str) -> Value {
    json!({"id":id,"schoolId":"eden","kind":"location","name":"Room 7","createdAt":"2026-10-01T00:00:00.000Z"})
}
fn reservation(id: &str, class: &str) -> Value {
    json!({"id":id,"resourceId":"room","classGroupId":class,"createdAt":"2026-10-01T00:00:00.000Z"})
}

#[test]
fn provisioning_replays_the_same_completed_school() {
    scenario(|s| {
        let body: Value = serde_json::from_str(include_str!("../fixtures/provision.json")).unwrap();
        let first = s.ok(Provision, body.clone());
        let again = s.ok(Provision, body.clone());
        assert_eq!(first["schoolId"], body["schoolId"]);
        assert_eq!(first["status"]["wizardCompleted"], true);
        assert_eq!(first["structure"]["classGroupCount"], 2);
        assert!(!first["replayed"].as_bool().unwrap_or(false));
        assert_eq!(again["replayed"], true);
        for key in ["schoolId", "periodId", "yearId"] {
            assert!(!first[key].as_str().unwrap().is_empty());
            assert_eq!(first[key], again[key]);
        }
        let state = |v: &Value| {
            let phases = v["phases"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| &p["phase"])
                .collect::<Vec<_>>();
            json!({
                "schoolId": v["schoolId"], "status": v["status"], "staff": v["staff"],
                "structure": v["structure"], "phases": phases
            })
        };
        assert_eq!(state(&first), state(&again));
        state(&again)
    })
}

#[test]
fn enrollment_respects_capacity_and_survives_reopen() {
    scenario(|s| {
        assert!(s.roster("a").is_empty());
        let mut row = s.enroll();
        s.conflict(
            Enroll,
            enrollment("s2", "e2"),
            "CLASS_GROUP_CAPACITY_EXCEEDED",
        );
        s.restart();
        assert_eq!(s.roster("a"), [json!("s1")]);
        assert_eq!(row["academicYearId"], "y1");
        assert!(row.as_object_mut().unwrap().remove("createdAt").is_some());
        row
    })
}

#[test]
fn failed_promotion_keeps_the_old_roster_then_moves_the_student() {
    scenario(|s| {
        s.enroll();
        let mut command = json!({
            "enrollmentId": "e1", "nextEnrollmentId": "e1", "nextClassGroupId": "b",
            "effectiveAt": "2027-09-01T00:00:00.000Z"
        });
        s.conflict(Promote, command.clone(), "ENROLLMENT_ID_ALREADY_EXISTS");
        assert_eq!(s.roster("a"), [json!("s1")]);
        assert!(s.roster("b").is_empty());
        command["nextEnrollmentId"] = json!("next");
        let next = s.ok(Promote, command);
        assert_eq!(next["academicYearId"], "y2");
        assert_eq!(next["previousEnrollmentId"], "e1");
        s.restart();
        assert!(s.roster("a").is_empty());
        assert_eq!(s.roster("b"), [json!("s1")]);
        json!([
            next["id"],
            next["status"],
            next["academicYearId"],
            s.roster("b")
        ])
    })
}

#[test]
fn school_year_scope_limits_reads() {
    scenario(|s| {
        s.enroll();
        s.fails(
            NextYear,
            Roster,
            json!({"classGroupId":"a"}),
            Failure::Forbidden,
        );
        let sheet = s.ok(Submit, attendance());
        let query = json!({"sheetId":sheet["id"]});
        s.fails(NextYear, Sheet, query.clone(), Failure::Forbidden);
        let detail = s.ok(Sheet, query);
        assert_eq!(detail["marks"][0]["status"], "absent");
        json!(detail["marks"][0]["studentId"])
    })
}

#[test]
fn attendance_replay_and_post_submission_lock() {
    scenario(|s| {
        s.enroll();
        let sheet = s.ok(Submit, attendance());
        s.restart();
        assert_eq!(s.ok(Submit, attendance()), sheet);
        assert_eq!(sheet["version"], 1);
        assert_eq!(sheet["status"], "submitted");
        let mut changed = attendance();
        changed["requestId"] = json!("777f28a4-0762-4ade-a38b-3b9460f8472c");
        changed["expectedVersion"] = json!(1);
        changed["entries"][0]["status"] = json!("present");
        s.conflict(Submit, changed, "CORRECTION_REQUIRED");
        let detail = s.ok(Sheet, json!({"sheetId":sheet["id"]}));
        assert_eq!(detail["marks"][0]["status"], "absent");
        json!({
            "id": sheet["id"], "roster": sheet["rosterStudentIds"],
            "event": sheet["history"][0]["payload"], "version": sheet["version"]
        })
    })
}

#[test]
fn stale_attendance_version_does_not_consume_the_retry() {
    scenario(|s| {
        s.enroll();
        let mut draft = attendance();
        draft["requestId"] = json!("c66f2326-4331-4cd5-82cf-89423a982519");
        let first = s.ok(Draft, draft);
        assert_eq!(first["version"], 1);
        s.conflict(Submit, attendance(), "ATTENDANCE_VERSION_CONFLICT");
        let mut submission = attendance();
        submission["expectedVersion"] = first["version"].clone();
        let sheet = s.ok(Submit, submission);
        assert_eq!(sheet["version"], 2);
        assert_eq!(sheet["history"].as_array().unwrap().len(), 2);
        json!([sheet["status"], sheet["version"], sheet["draftEntries"]])
    })
}

#[test]
fn teacher_authority_is_rechecked_before_receipt_replay() {
    scenario(|s| {
        s.enroll();
        let before = s.as_role(Teacher, Draft, attendance());
        s.ok(
            SetTeacher,
            json!({"teacherId":"teacher-id","isActive":false}),
        );
        s.fails(Teacher, Draft, attendance(), Failure::Forbidden);
        s.ok(
            SetTeacher,
            json!({"teacherId":"teacher-id","isActive":true}),
        );
        assert_eq!(s.as_role(Teacher, Draft, attendance()), before);
        s.ok(RemoveAssignment, json!({"teacherAssignmentId":"home-a"}));
        s.fails(Teacher, Draft, attendance(), Failure::Forbidden);
        json!([before["status"], before["version"]])
    })
}

#[test]
fn suspension_blocks_reads_writes_and_replays_until_restored() {
    scenario(|s| {
        s.enroll();
        let receipt = s.ok(Pay, payment());
        s.active(false, 1);
        for (op, body) in [
            (Roster, json!({"classGroupId":"a"})),
            (Submit, attendance()),
            (Pay, payment()),
        ] {
            s.fails(Staff, op, body, Failure::Suspended);
        }
        s.active(true, 2);
        assert_eq!(s.ok(Pay, payment()), receipt);
        assert_eq!(s.balance("y1"), 300);
        let sheet = s.ok(Submit, attendance());
        assert_eq!(sheet["version"], 1);
        json!([s.roster("a"), s.balance("y1"), sheet["version"]])
    })
}

#[test]
fn lost_payment_reply_and_refund_retry_change_the_ledger_once() {
    scenario(|s| {
        s.enroll();
        assert_eq!(s.balance("y1"), 0);
        s.ok(Pay, payment());
        s.restart();
        let receipt = s.ok(Pay, payment());
        assert_eq!(s.balance("y1"), 300);
        let refund = refund_request(&receipt, 100);
        let paid = s.ok(Refund, refund.clone());
        assert_eq!(s.ok(Refund, refund), paid);
        assert_eq!(s.balance("y1"), 200);
        json!([receipt["id"], paid["id"], s.balance("y1")])
    })
}

#[test]
fn rejected_refund_leaves_the_full_balance_available() {
    scenario(|s| {
        s.enroll();
        let receipt = s.ok(Pay, payment());
        let mut refund = refund_request(&receipt, 301);
        s.conflict(Refund, refund.clone(), "REFUND_EXCEEDS_AVAILABLE");
        assert_eq!(s.balance("y1"), 300);
        refund["amount"] = json!(300);
        s.ok(Refund, refund);
        assert_eq!(s.balance("y1"), 0);
        json!(s.balance("y1"))
    })
}

#[test]
fn a_late_batch_error_rolls_back_the_first_write() {
    scenario(|s| {
        let before = s.ok(Resources, json!({}));
        let mut invalid = room("second");
        invalid["schoolId"] = json!("other");
        s.fails(
            Staff,
            SaveResources,
            json!({"entities":[room("first"),invalid]}),
            Failure::Forbidden,
        );
        s.restart();
        assert_eq!(s.ok(Resources, json!({})), before);
        let saved = s.ok(
            SaveResources,
            json!({"entities":[room("first"),room("second")]}),
        );
        assert_eq!(saved["ids"], json!(["first", "second"]));
        let rows = s.ok(Resources, json!({}));
        assert_eq!(
            rows.as_array().unwrap().len(),
            before.as_array().unwrap().len() + 2
        );
        saved
    })
}

#[test]
fn a_class_reservation_excludes_other_classes() {
    scenario(|s| {
        s.ok(SaveResources, json!({"entities":[room("room")]}));
        let held = s.ok(Reserve, reservation("hold", "a"));
        s.conflict(
            Reserve,
            reservation("other", "b"),
            "RESOURCE_ALREADY_ASSIGNED_TO_CLASS",
        );
        assert_eq!(held["classGroupId"], "a");
        json!([held["resourceId"], held["classGroupId"]])
    })
}

#[test]
fn document_batch_denials_are_local_and_replay_keeps_ids() {
    scenario(|s| {
        s.enroll();
        let batch: Value =
            serde_json::from_str(include_str!("../fixtures/document-batch.json")).unwrap();
        let first = s.ok(Batch, batch.clone());
        assert_eq!(first["items"][0]["failureCode"], "DOCUMENT_SOURCE_MISSING");
        assert_eq!(first["items"][1]["status"], "requested");
        let id = first["items"][1]["issuanceId"].as_str().unwrap();
        assert!(!id.is_empty() && id != "untrusted");
        s.restart();
        assert_eq!(s.ok(Batch, batch), first);
        let mut rows = first["items"].clone();
        rows[1].as_object_mut().unwrap().remove("issuanceId");
        rows
    })
}

#[test]
fn invalid_batch_does_not_advance_document_numbering() {
    scenario(|s| {
        s.enroll();
        s.fails(
            Staff,
            Batch,
            json!({"requestId":"empty","templateKey":"schooling-certificate.v1","items":[]}),
            Failure::Invalid,
        );
        let request = certificate("official", "certificate");
        let initial = s.ok(Issue, request.clone());
        assert_eq!(initial["number"], "SCHOOLIN-2026-2027-000001");
        assert_eq!(s.ok(Issue, request)["number"], initial["number"]);
        let stored = s.ok(Document, json!({"id":initial["id"]}));
        assert_eq!(stored["number"], initial["number"]);
        json!([stored["id"], stored["number"]])
    })
}

#[test]
fn conversation_replay_and_stale_reply_preserve_the_winning_message() {
    scenario(|s| {
        s.enroll();
        let first = s.thread();
        let id = &first["id"];
        assert_eq!(s.thread()["id"], *id);
        let mut reply = json!({
            "conversationId": id, "expectedVersion": first["version"],
            "requestId": "7d3670e4-a01d-47d2-8834-e38a07f4e809", "body": "Nine"
        });
        let sent = s.as_role(Teacher, ReplyTo, reply.clone());
        reply["body"] = json!("Ten");
        reply["requestId"] = json!("6ff7a193-477e-44ea-888f-b7ddc96a8185");
        s.fails(
            Teacher,
            ReplyTo,
            reply,
            Failure::Conflict("CONVERSATION_CHANGED".into()),
        );
        let detail = s.as_role(Guardian, Thread, json!({"conversationId":id}));
        let messages = detail["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 2);
        assert!(messages.iter().any(|m| m["body"] == "Nine"));
        json!([
            sent["version"],
            messages.iter().map(|m| &m["body"]).collect::<Vec<_>>()
        ])
    })
}

#[test]
fn conversation_visibility_follows_live_teacher_assignments() {
    scenario(|s| {
        s.enroll();
        let thread = s.thread();
        let request = json!({"conversationId":thread["id"]});
        s.ok(RemoveAssignment, json!({"teacherAssignmentId":"home-a"}));
        let visible = s.as_role(Teacher, Thread, request.clone());
        s.ok(RemoveAssignment, json!({"teacherAssignmentId":"lit-a"}));
        s.fails(Teacher, Thread, request, Failure::Forbidden);
        json!(visible["messages"][0]["body"])
    })
}

#[test]
fn lost_school_commit_reply_resumes_the_original_provisioning() {
    scenario(|s| {
        let request: Value =
            serde_json::from_str(include_str!("../fixtures/provision.json")).unwrap();
        s.0.lose_setup_reply();
        s.fails(Staff, Provision, request.clone(), Failure::Unavailable);
        let recovered = s.ok(Provision, request.clone());
        assert_eq!(recovered["schoolId"], request["schoolId"]);
        assert_eq!(recovered["replayed"], true);
        assert_eq!(recovered["status"]["wizardCompleted"], true);
        let again = s.ok(Provision, request);
        assert_eq!(recovered["yearId"], again["yearId"]);
        assert_eq!(recovered["periodId"], again["periodId"]);
        json!([
            recovered["schoolId"],
            recovered["status"],
            recovered["structure"]
        ])
    })
}

#[test]
fn second_document_storage_failure_rolls_back_numbers_and_receipts() {
    scenario(|s| {
        s.enroll();
        let request = json!({"templateKey":"schooling-certificate.v1","requestId":"two","items":[
            {"sourceId":"e1","requestId":"one"},{"sourceId":"e1","requestId":"another"}
        ]});
        s.0.fail_second_document(true);
        s.fails(Staff, Batch, request.clone(), Failure::Unavailable);
        s.0.fail_second_document(false);
        s.restart();
        let check = s.ok(Issue, certificate("check", "check"));
        assert_eq!(check["number"], "SCHOOLIN-2026-2027-000001");
        let issued = s.ok(Batch, request.clone());
        assert_eq!(s.ok(Batch, request), issued);
        let mut numbers = vec![];
        for item in issued["items"].as_array().unwrap() {
            assert_eq!(item["status"], "requested");
            let saved = s.ok(Document, json!({"id":item["issuanceId"]}));
            numbers.push(saved["number"].clone());
        }
        assert_eq!(
            numbers,
            [
                json!("SCHOOLIN-2026-2027-000002"),
                json!("SCHOOLIN-2026-2027-000003")
            ]
        );
        json!(numbers)
    })
}

#[test]
fn concurrent_enrollments_for_the_last_seat_leave_one_committed_student() {
    scenario(|s| {
        assert!(s.roster("a").is_empty());
        let attempts = [enrollment("s1", "e1"), enrollment("s2", "e2")];
        let replies = s.0.concurrent_enrollments(attempts.clone());
        let winner = replies.iter().position(Result::is_ok).expect("one winner");
        let saved = replies[winner].as_ref().unwrap();
        assert_eq!(saved["id"], attempts[winner]["id"]);
        assert_eq!(saved["studentId"], attempts[winner]["studentId"]);
        assert_eq!(saved["status"], "active");
        let conflict = "CLASS_GROUP_CAPACITY_EXCEEDED";
        assert_eq!(replies[1 - winner], Err(Failure::Conflict(conflict.into())));
        s.restart();
        let roster = s.roster("a");
        assert_eq!(roster, [saved["studentId"].clone()]);
        s.conflict(Enroll, attempts[1 - winner].clone(), conflict);
        assert_eq!(s.roster("a"), roster);
        // The scheduler chooses the winner. Compare the durable invariant.
        json!([saved["status"], conflict, roster.len()])
    })
}
