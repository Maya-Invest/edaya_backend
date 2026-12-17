//! A school-scoped routing hint. Never supplies a session, grant or request field.
use super::*;

#[derive(Clone, Debug, Ord, PartialOrd, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Selector {
    Year(String),
    Resource(String, String),
    Default,
}

impl Selector {
    pub fn from_request(path: &str, b: &Value, year: Option<&str>) -> Self {
        // Student history is year-scoped. A stale class filter from a
        // timetable must not redirect this read into another year's store.
        if path == "/core/queries/get-student-session-history"
            && let Some(year) = b["academicYearId"].as_str()
        {
            return Self::Year(year.to_owned());
        }
        let resource = |kind: &str, id: &str| Self::Resource(kind.to_owned(), id.to_owned());
        for item in [
            b,
            &b["occurrence"],
            &b["entities"][0],
            &b["items"][0],
            &b["entity"],
            &b["proposal"],
        ] {
            if let Some(id) = item["classGroupId"]
                .as_str()
                .or_else(|| item["classGroupIds"][0].as_str())
            {
                return resource("classes", id);
            }
            if let Some(id) = item["academicYearId"].as_str() {
                return Self::Year(id.to_owned());
            }
            for (key, table) in [
                ("lessonSessionId", "lessons"),
                ("classSubjectId", "class_subjects"),
                ("teacherAssignmentId", "teacher_assignments"),
                ("assessmentId", "assessment_events"),
                ("academicPeriodId", "academic_periods"),
                ("periodId", "academic_periods"),
                ("campaignId", "feedback_rounds"),
                ("recordId", "attendance_marks"),
                ("attendanceId", "attendance_marks"),
                ("correctionId", "teacher_corrections"),
                ("classSubjectMatterId", "class_subject_matters"),
                ("assignmentId", "resource_allocations"),
                ("lessonSessionIds", "lessons"),
                ("classSubjectIds", "class_subjects"),
            ] {
                if let Some(id) = item[key].as_str().or_else(|| item[key][0].as_str()) {
                    return resource(table, id);
                }
            }
            if let Some(id) = item["sheetId"].as_str() {
                if let Some(lesson) = id.strip_prefix("lesson:") {
                    return resource("lessons", lesson);
                }
                if let Some((class, _)) = id.strip_prefix("daily:").and_then(|s| s.rsplit_once(':'))
                {
                    return resource("classes", class);
                }
                return resource("attendance_sheets", id);
            }
        }
        let last = path.rsplit('/').next().unwrap_or_default();
        let table = if path.contains("family-feedback-campaign") {
            "feedback_rounds"
        } else if path.contains("teacher-academic-year-profile") {
            "teacher_annual_profiles"
        } else {
            match path.split('/').nth(3).unwrap_or_default() {
                "teacher-assignments" => "teacher_assignments",
                "teacher-unavailabilities" => "teacher_absences",
                "resource-assignments" => "resource_allocations",
                "schedules" => "schedules",
                "lesson-sessions" => "lessons",
                "attendance-sheets" => "attendance_sheets",
                "calendar-events" => "calendar_events",
                "attendance-records" => "attendance_marks",
                "class-subject-matters" => "class_subject_matters",
                "class-subject-progress" => "class_subject_progress",
                "assessments" => "assessment_events",
                "assessment-results" => "assessment_results",
                "report-modules" => "report_modules",
                "results" => "report_cards",
                _ => "",
            }
        };
        if !table.is_empty() {
            if let Some(id) = b["id"].as_str().or_else(|| b["ids"][0].as_str()) {
                return resource(table, id);
            }
            if path.starts_with("/core/entities/")
                && !matches!(
                    last,
                    "list"
                        | "one"
                        | "count"
                        | "delete"
                        | "batch-delete"
                        | "batch-upsert"
                        | "upsert"
                )
            {
                return resource(table, last);
            }
        }
        if let Some(id) = b["targetId"]
            .as_str()
            .or_else(|| b["proposal"]["targetId"].as_str())
        {
            return resource("target", id);
        }
        year.map(|y| Self::Year(y.into())).unwrap_or(Self::Default)
    }
    pub fn resolve(&self, db: &impl Sql) -> Result<Option<String>> {
        let (table,id)=match self{
            Self::Default=>return Ok(db.documents("SELECT id AS doc FROM years WHERE json_extract(doc,'$.status')='published' UNION ALL SELECT id FROM (SELECT id FROM years ORDER BY rowid LIMIT 1) LIMIT 1",&[])?.pop()),
            Self::Year(id)=>return Ok(db.documents("SELECT id AS doc FROM years WHERE id=?",&[id])?.pop()),
            Self::Resource(t,id)=>(t.as_str(),id),
        };
        // Only literal table names on this list may enter a statement.
        let sql=match table{
            "classes"|"academic_periods"|"teacher_assignments"|"teacher_annual_profiles"|"teacher_absences"|"calendar_events"=>format!("SELECT year AS doc FROM {table} WHERE id=?"),
            "lessons"|"class_subjects"|"assessment_events"|"attendance_sheets"|"schedules"|"teacher_corrections"|"report_cards"|"feedback_targets"=>format!("SELECT c.year AS doc FROM {table} r JOIN classes c ON r.class=c.id WHERE r.id=?"),
            "feedback_rounds"|"report_modules"=>format!("SELECT doc->>'$.academicYearId' AS doc FROM {table} WHERE id=? AND doc->>'$.academicYearId' IS NOT NULL"),
            "class_subject_matters"=>"SELECT c.year AS doc FROM class_subject_matters r JOIN class_subjects s ON s.id=r.doc->>'$.classSubjectId' JOIN classes c ON s.class=c.id WHERE r.id=?".into(),
            "resource_allocations"=>"SELECT c.year AS doc FROM resource_allocations r LEFT JOIN lessons l ON l.id=r.lesson LEFT JOIN assessment_events a ON a.id=r.assessment JOIN classes c ON c.id=coalesce(r.class,l.class,a.class) WHERE r.id=?".into(),
            "attendance_marks"=>"SELECT c.year AS doc FROM attendance_marks r JOIN attendance_sheets s ON s.id=r.sheet JOIN classes c ON c.id=s.class WHERE r.id=?".into(),
            "assessment_results"=>"SELECT c.year AS doc FROM assessment_results r JOIN assessment_events e ON e.id=r.assessment JOIN classes c ON c.id=e.class WHERE r.id=?".into(),
            "class_subject_progress"=>"SELECT c.year AS doc FROM class_subject_progress r JOIN lessons l ON l.id=r.lesson JOIN classes c ON c.id=l.class WHERE r.id=?".into(),
            "target"=>"SELECT year AS doc FROM classes WHERE id IN (SELECT class FROM feedback_targets WHERE id=?1 UNION SELECT class FROM lessons WHERE id=?1 UNION SELECT class FROM assessment_events WHERE id=?1 UNION SELECT class FROM report_cards WHERE id=?1)".into(),
            _=>return Err(Error::Forbidden),
        };
        Ok(db.documents(&sql, &[id])?.pop())
    }
}
