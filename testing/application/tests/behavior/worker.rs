//! A private pipe to a fresh Miniflare instance for this scenario.
//! Only the transport adapter knows URL paths and HTTP status codes.
use super::{Driver, Failure, Op, Reply, Role};
use serde_json::{Value, json};
use std::{
    env,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdout, Command, Stdio},
};

pub struct Worker {
    child: Child,
    replies: BufReader<ChildStdout>,
}

impl Worker {
    pub fn new(school: Value, platform: Value) -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut child = Command::new("node")
            .current_dir(root)
            .arg("tooling/cloudflare/behavior.mjs")
            .arg(env::var_os("EDAYA_BEHAVIOR_BUILD").expect("Missing Worker build path"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("start Miniflare");
        let replies = BufReader::new(child.stdout.take().unwrap());
        let mut worker = Self { child, replies };
        let ready = worker.exchange(json!({"init":{"school":school,"platform":platform}}));
        assert_eq!(ready["ready"], true);
        worker
    }
    fn exchange(&mut self, input: Value) -> Value {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{input}").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        assert_ne!(
            self.replies.read_line(&mut line).unwrap(),
            0,
            "Miniflare exited before replying"
        );
        serde_json::from_str(&line)
            .unwrap_or_else(|e| panic!("Invalid Miniflare reply {line}: {e}"))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let status = self.child.wait().expect("wait for Miniflare");
        if !std::thread::panicking() {
            assert!(status.success(), "Miniflare exited with {status}");
        }
    }
}

impl Driver for Worker {
    fn upload(&mut self, grant: &Value, bytes: &[u8]) {
        let reply = self.exchange(
            json!({"upload":{"url":grant["uploadUrl"],"headers":grant["headers"],"bytes":bytes}}),
        );
        assert_eq!(reply["status"], 204, "{reply}");
    }
    fn advance_identity(&mut self, ms: i64) {
        assert_eq!(self.exchange(json!({"advance":ms}))["ready"], true);
    }
    fn account(&mut self, input: &edaya_identity::services::Call) -> super::AccountAnswer {
        let mut answer = self.exchange(json!({"account":input}));
        if let Some(code) = answer["error"].as_str() {
            return Err(code.to_owned());
        }
        Ok(serde_json::from_value(answer["ok"].take()).expect("account reply"))
    }
    fn lose_setup_reply(&mut self) {
        assert_eq!(self.exchange(json!({"loseSetupReply":true}))["ready"], true);
    }
    fn fail_second_document(&mut self, enabled: bool) {
        assert_eq!(self.exchange(json!({"failSecond":enabled}))["ready"], true);
    }
    fn concurrent_enrollments(&mut self, requests: [Value; 2]) -> [Reply; 2] {
        let responses: [Value; 2] = serde_json::from_value(self.exchange(
            json!({"concurrent":requests,"path":"commands/enroll-student","role":"Staff"}),
        ))
        .unwrap();
        responses.map(|r| reply(Role::Staff, Op::Enroll, r))
    }
    fn restart(&mut self) {
        assert_eq!(self.exchange(json!({"restart":true}))["ready"], true);
    }
    fn call(&mut self, role: Role, op: Op, body: Value) -> Reply {
        use Op::*;
        let path = match op {
            InstallStructure => "onboarding/apply-structure-template",
            CreateFee => "commands/create-catalog-service",
            Subscribe => "commands/enroll-students-in-service",
            Withdraw => "commands/cancel-service-enrollment",
            Charge => "commands/materialize-one-time-charge",
            Adjust => "commands/adjust-student-charge",
            Waive => "commands/waive-student-charge",
            VoidCharge => "commands/cancel-student-charge",
            Configure => "commands/update-school-configuration",
            SelectCourse => "commands/manage-student-subject-enrollments",
            CreateQuiz => "commands/create-assessment",
            EditQuiz => "commands/update-assessment",
            WriteMarks => "commands/record-assessment-results",
            WriteMark => "commands/record-assessment-result",
            Compliance => "commands/record-assessment-result-compliance",
            SubmitMarks => "commands/submit-assessment-marks",
            Reschedule => "commands/reschedule-occurrence",
            CancelLesson => "commands/cancel-lesson-session",
            EditLesson => "commands/update-lesson-session",
            TeacherHistory => "queries/get-teacher-session-history",
            StudentHistory => "queries/get-student-session-history",
            ClassSchedule => "queries/get-class-group-timetable",
            TeacherSchedule => "queries/get-teacher-timetable",
            CreateSignature => "commands/create-teacher-signature-upload",
            FinishSignature => "commands/complete-teacher-signature-upload",
            ClearSignature => "commands/clear-teacher-signature",
            CreateAsset => "commands/create-school-issuance-asset-upload",
            FinishAsset => "commands/complete-school-issuance-asset-upload",
            ClearAsset => "commands/clear-school-issuance-asset",
            InviteSchool => "platform/creation-invitations/issue",
            ChangeInvite => "platform/creation-invitations/act",
            Invites => "platform/creation-invitations/list",
            MailClaim => "internal-mail-claim",
            MailComplete => "internal-mail-complete",
            Review => "internal-claim-contact",
            Admit => "internal-claim-accept",
            Provision => "onboarding/provision",
            SetActive => "platform/schools/update",
            Enroll => "commands/enroll-student",
            Promote => "commands/promote-student",
            Roster => "queries/get-attendance-roster",
            Draft => "commands/save-attendance-draft",
            Submit => "commands/submit-attendance",
            Sheet => "queries/get-attendance-sheet-detail",
            SetTeacher => "commands/update-teacher-status",
            RemoveAssignment => "commands/remove-teacher-assignment",
            Pay => "commands/record-payment",
            Refund => "commands/refund-available-balance",
            Balance => "queries/get-student-finance-summary",
            Start => "commands/start-conversation",
            ReplyTo => "commands/reply-conversation",
            Thread => "queries/get-conversation",
            SaveResources => "entities/resources/batch-save",
            Resources => "entities/resources/list",
            Reserve => "entities/resource-assignments/save",
            Issue => "commands/request-document-issuance",
            Document => "queries/get-document-issuance",
            Batch => "commands/request-document-issuance-batch",
        };
        reply(
            role,
            op,
            self.exchange(json!({"role":format!("{role:?}"),"path":path,"body":body})),
        )
    }
}

fn reply(role: Role, op: Op, mut response: Value) -> Reply {
    let code = response["body"]["code"].as_str().unwrap_or_default();
    match response["status"].as_u64() {
        Some(200) => Ok(response["body"].take()),
        Some(400) => Err(Failure::Invalid),
        Some(403) if code == "SCHOOL_SUSPENDED" => Err(Failure::Suspended),
        Some(403) if code == "forbidden" => Err(Failure::Forbidden),
        Some(500 | 503) => Err(Failure::Unavailable),
        Some(409) => Err(Failure::Conflict(code.to_owned())),
        _ => panic!("{role:?} {op:?}: unexpected Worker response {response}"),
    }
}
