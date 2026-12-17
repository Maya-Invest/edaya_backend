use super::*;

fn move_lesson() -> Value {
    json!({"lessonSessionId":"lesson-1","startsAt":"2026-09-11T09:00:00Z","endsAt":"2026-09-11T10:00:00Z"})
}
fn dates() -> Value {
    json!({"startDate":"2026-09-01","endDate":"2026-09-30","teacherId":"teacher-id","academicYearId":"y1","classGroupId":"a"})
}

#[test]
fn teacher_history_excludes_cancelled_lessons_and_other_teachers() {
    scenario(|s| {
        let q = dates();
        s.fails(Teacher, Reschedule, move_lesson(), Failure::Forbidden);
        s.ok(Reschedule, move_lesson());
        s.ok(
            EditLesson,
            json!({"lessonSessionId":"lesson-1","displayLabel":"  Workshop  "}),
        );
        let schedule = s.as_role(Teacher, TeacherSchedule, q.clone());
        assert_eq!(schedule["events"].as_array().unwrap().len(), 1);
        let entries = s.as_role(Teacher, TeacherHistory, q.clone());
        assert_eq!(
            entries["entries"][0]["lessonSessionId"], "lesson-1",
            "{entries}"
        );
        assert_eq!(entries["entries"][0]["attendanceComplete"], false);
        let mut foreign = q.clone();
        foreign["teacherId"] = json!("another");
        s.fails(Teacher, TeacherHistory, foreign.clone(), Failure::Forbidden);
        s.fails(Teacher, TeacherSchedule, foreign, Failure::Forbidden);
        s.fails(Guardian, TeacherSchedule, q.clone(), Failure::Forbidden);
        s.ok(CancelLesson, json!({"lessonSessionId":"lesson-1"}));
        s.restart();
        s.conflict(Reschedule, move_lesson(), "OCCURRENCE_IMMUTABLE");
        let history = s.as_role(Teacher, TeacherHistory, q);
        assert_eq!(history["entries"], json!([]));
        history["entries"].clone()
    })
}
#[test]
fn guardian_schedule_and_attendance_history_require_a_linked_enrollment() {
    scenario(|s| {
        let mut q = dates();
        s.fails(Guardian, ClassSchedule, q.clone(), Failure::Forbidden);
        s.enroll();
        s.ok(Submit, attendance());
        s.ok(Reschedule, move_lesson());
        let events = s.as_role(Guardian, ClassSchedule, q.clone());
        assert_eq!(events["events"][0]["lessonSessionId"], "lesson-1");
        assert_eq!(
            s.as_role(Teacher, ClassSchedule, q.clone())["events"],
            events["events"]
        );
        q["classGroupId"] = json!("b");
        s.fails(Guardian, ClassSchedule, q.clone(), Failure::Forbidden);
        s.fails(Teacher, ClassSchedule, q.clone(), Failure::Forbidden);
        let mut q = json!({"startDate":"2026-09-01","endDate":"2026-09-30","academicYearId":"y1","studentId":"s2"});
        assert_eq!(
            s.as_role(Guardian, StudentHistory, q.clone())["entries"],
            json!([])
        );
        q["studentId"] = json!("unlinked");
        s.fails(Guardian, StudentHistory, q.clone(), Failure::Forbidden);
        q["studentId"] = json!("s1");
        let history = s.as_role(Guardian, StudentHistory, q);
        let row = history["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["kind"] == "daily")
            .unwrap_or_else(|| panic!("missing daily attendance: {history}"));
        assert_eq!(row["attendance"]["status"], "absent");
        row["attendance"].clone()
    })
}

#[test]
fn scheduling_policy_is_atomic_and_prevents_overlapping_lessons() {
    with_fixture(
        |seed| {
            let mut busy = seed["lessons"][0].clone();
            busy["id"] = json!("busy");
            busy["startsAt"] = json!("2026-09-11T09:30:00Z");
            busy["endsAt"] = json!("2026-09-11T10:30:00Z");
            seed["lessons"].as_array_mut().unwrap().push(busy);
        },
        |s| {
            let policy = json!({"schoolId":"eden","timeZone":"Africa/Abidjan",
            "publicBrandingPurposes":["school.logo","school.crest","school.logo"],
            "enforceScheduleConflicts":true,"timetableGenerationMode":"weekly",
            "timetableMinPeriodSpan":2,"timetableMaxPeriodSpan":3,
            "timetableEnforceWorkloadFulfillment":true,"timetableExcludeBreakSlots":true,
            "timetableMinDayGapSameSubject":2,"timetablePreferredPeriodDefinitionIds":[" pd1 "],
            "timetableAllowUnassignedTeacherPlacements":false,"timetableUseHomeroomTeacherFallback":true});
            let saved = s.ok(Configure, policy);
            assert_eq!(
                saved["timetablePreferredPeriodDefinitionIds"],
                json!(["pd1"])
            );
            assert_eq!(
                saved["publicBrandingPurposes"],
                json!(["school.logo", "school.crest"])
            );
            for (k, v) in [
                ("timeZone", json!("Unknown/City")),
                ("timetableMaxPeriodSpan", json!(1)),
                ("publicBrandingPurposes", json!(["school.signature"])),
            ] {
                s.fails(
                    Staff,
                    Configure,
                    json!({"schoolId":"eden","enforceScheduleConflicts":false,k:v}),
                    Failure::Invalid,
                );
            }
            s.restart();
            s.conflict(Reschedule, move_lesson(), "SCHEDULE_CONFLICT");
            let check = s.ok(Configure, json!({"schoolId":"eden"}));
            assert_eq!(check, saved);
            let events = s.ok(ClassSchedule, dates())["events"].clone();
            assert_eq!(events.as_array().unwrap().len(), 1);
            assert_eq!(events[0]["lessonSessionId"], "busy");
            s.ok(CancelLesson, json!({"lessonSessionId":"busy"}));
            s.ok(Reschedule, move_lesson());
            json!([
                check["enforceScheduleConflicts"],
                check["timetableMinPeriodSpan"],
                events[0]["lessonSessionId"]
            ])
        },
    )
}

#[test]
fn guardian_history_requires_evidence_of_past_lesson_participation() {
    with_fixture(
        |seed| {
            seed["subjects"][0]["isOptional"] = json!(false);
            seed["classes"][0]["attendanceMode"] = json!("session");
            seed["lessons"][0]["startsAt"] = json!("2026-09-11T09:00:00Z");
            seed["lessons"][0]["endsAt"] = json!("2026-09-11T10:00:00Z");
        },
        |s| {
            s.enroll();
            let q = json!({"startDate":"2026-09-01","endDate":"2026-09-30","academicYearId":"y1","studentId":"s1"});
            let initial = s.as_role(Guardian, StudentHistory, q.clone());
            assert_eq!(initial["entries"], json!([]));
            let mut mark = attendance();
            mark["occurrence"] = json!({"kind":"lesson","lessonSessionId":"lesson-1"});
            s.ok(Submit, mark);
            s.restart();
            let history = s.as_role(Guardian, StudentHistory, q);
            let entries = history["entries"].as_array().unwrap();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0]["attendance"]["status"], "absent");
            assert_eq!(entries[0]["lessonSessionId"], "lesson-1");
            entries[0]["attendance"].clone()
        },
    )
}
