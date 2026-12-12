CREATE TABLE IF NOT EXISTS school (slot INTEGER PRIMARY KEY CHECK(slot=1), doc TEXT NOT NULL CHECK(json_valid(doc)), school_id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL);
CREATE TABLE IF NOT EXISTS years (
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE
);
CREATE UNIQUE INDEX IF NOT EXISTS published_year ON years(json_extract(doc,'$.status'))
    WHERE json_extract(doc,'$.status')='published';
CREATE TABLE IF NOT EXISTS profiles (
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    subject TEXT GENERATED ALWAYS AS (json_extract(doc,'$.subjectId')) STORED NOT NULL,
    kind TEXT GENERATED ALWAYS AS (json_extract(doc,'$.kind')) STORED NOT NULL,
    actor TEXT GENERATED ALWAYS AS (json_extract(doc,'$.actorId')) STORED NOT NULL,
    UNIQUE(subject,kind,actor)
);
CREATE TABLE IF NOT EXISTS classes (
    label_key TEXT NOT NULL,
    id_key TEXT NOT NULL,
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    year TEXT GENERATED ALWAYS AS (json_extract(doc,'$.academicYearId')) STORED NOT NULL REFERENCES years(id)
);
CREATE TABLE IF NOT EXISTS students (
    sort_key TEXT NOT NULL,
    name_key TEXT NOT NULL,
    reverse_key TEXT NOT NULL,
    identifier_key TEXT NOT NULL,
    compact_key TEXT NOT NULL,
    global_key TEXT NOT NULL,
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE
);
-- Stable page order for roster and French name sorts, including the id tie-breaker.
CREATE INDEX IF NOT EXISTS student_roster_order ON students(doc->>'$.lastName',doc->>'$.firstName',id);
CREATE INDEX IF NOT EXISTS student_name_order ON students(sort_key,id);
CREATE TABLE IF NOT EXISTS enrollments (
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    student TEXT GENERATED ALWAYS AS (json_extract(doc,'$.studentId')) STORED NOT NULL REFERENCES students(id),
    class TEXT GENERATED ALWAYS AS (json_extract(doc,'$.classGroupId')) STORED NOT NULL REFERENCES classes(id),
    ordinal INTEGER GENERATED ALWAYS AS (json_extract(doc,'$.enrollmentIndex')) STORED NOT NULL CHECK(ordinal>0),
    status TEXT GENERATED ALWAYS AS (json_extract(doc,'$.status')) STORED NOT NULL CHECK(status IN ('active','closed')),
    UNIQUE(student,ordinal)
);
CREATE UNIQUE INDEX IF NOT EXISTS one_active ON enrollments(student) WHERE status='active';
CREATE INDEX IF NOT EXISTS class_roster ON enrollments(class,status,student);
CREATE TABLE IF NOT EXISTS lessons(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    class TEXT GENERATED ALWAYS AS (json_extract(doc,'$.classGroupId')) STORED NOT NULL REFERENCES classes(id)
);
CREATE TABLE IF NOT EXISTS subjects(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    year TEXT GENERATED ALWAYS AS (json_extract(doc,'$.academicYearId')) STORED NOT NULL REFERENCES years(id)
);
CREATE TABLE IF NOT EXISTS class_subjects(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    class TEXT GENERATED ALWAYS AS (json_extract(doc,'$.classGroupId')) STORED NOT NULL REFERENCES classes(id),
    subject TEXT GENERATED ALWAYS AS (json_extract(doc,'$.subjectId')) STORED NOT NULL REFERENCES subjects(id),
    UNIQUE(class,subject)
);
CREATE TABLE IF NOT EXISTS subject_enrollments(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    placement TEXT GENERATED ALWAYS AS (json_extract(doc,'$.studentClassEnrollmentId')) STORED NOT NULL REFERENCES enrollments(id),
    offering TEXT GENERATED ALWAYS AS (json_extract(doc,'$.classSubjectId')) STORED NOT NULL REFERENCES class_subjects(id)
);
CREATE INDEX IF NOT EXISTS student_selections ON subject_enrollments(placement,offering);
CREATE TABLE IF NOT EXISTS attendance_sheets(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    class TEXT GENERATED ALWAYS AS (json_extract(doc,'$.classGroupId')) STORED NOT NULL REFERENCES classes(id),
    day TEXT GENERATED ALWAYS AS (json_extract(doc,'$.date')) STORED NOT NULL,
    kind TEXT GENERATED ALWAYS AS (json_extract(doc,'$.kind')) STORED NOT NULL
);
CREATE INDEX IF NOT EXISTS daily_sheets ON attendance_sheets(class,kind,day);
CREATE TABLE IF NOT EXISTS attendance_marks(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    sheet TEXT GENERATED ALWAYS AS (json_extract(doc,'$.sheetId')) STORED NOT NULL REFERENCES attendance_sheets(id),
    student TEXT GENERATED ALWAYS AS (json_extract(doc,'$.studentId')) STORED NOT NULL REFERENCES students(id),
    UNIQUE(sheet,student)
);
CREATE INDEX IF NOT EXISTS student_attendance ON attendance_marks(student,sheet);
CREATE INDEX IF NOT EXISTS pending_justifications ON attendance_marks(sheet)
    WHERE doc->>'$.justificationStatus'='pending';
CREATE TABLE IF NOT EXISTS command_receipts(
    scope TEXT PRIMARY KEY NOT NULL, digest TEXT NOT NULL, result TEXT NOT NULL CHECK(json_valid(result))
);
CREATE TABLE IF NOT EXISTS command_audit(
    scope TEXT PRIMARY KEY NOT NULL REFERENCES command_receipts(scope),
    action TEXT NOT NULL, actor TEXT NOT NULL, resource TEXT NOT NULL, recorded_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS command_outbox(
    scope TEXT NOT NULL REFERENCES command_receipts(scope),
    event TEXT NOT NULL, resource TEXT NOT NULL, processed_at TEXT,
    PRIMARY KEY(scope,event)
);

CREATE TABLE IF NOT EXISTS guardians (
    search_key TEXT NOT NULL DEFAULT '',
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS guardian_links (
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    guardian TEXT GENERATED ALWAYS AS (json_extract(doc,'$.guardianId')) STORED NOT NULL REFERENCES guardians(id),
    student TEXT GENERATED ALWAYS AS (json_extract(doc,'$.studentId')) STORED NOT NULL REFERENCES students(id),
    priority INTEGER GENERATED ALWAYS AS (json_extract(doc,'$.emergencyContactPriority')) STORED CHECK(priority>0),
    UNIQUE(student,priority),
    UNIQUE (guardian, student)
);
CREATE TABLE IF NOT EXISTS mark_history (
    mark TEXT NOT NULL REFERENCES attendance_marks(id),
    version INTEGER NOT NULL CHECK(version>0),
    action TEXT NOT NULL,
    subject TEXT NOT NULL,
    recorded_at TEXT NOT NULL,
    payload TEXT NOT NULL CHECK(json_valid(payload)),
    PRIMARY KEY(mark,version)
);

CREATE TABLE IF NOT EXISTS staff_members(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE
);

CREATE TABLE IF NOT EXISTS academic_periods(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    year TEXT GENERATED ALWAYS AS (json_extract(doc,'$.academicYearId')) STORED NOT NULL REFERENCES years(id)
);

CREATE TABLE IF NOT EXISTS period_definitions(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    year TEXT GENERATED ALWAYS AS (json_extract(doc,'$.academicYearId')) STORED NOT NULL REFERENCES years(id)
);

CREATE TABLE IF NOT EXISTS grade_levels(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE
);
-- School-local projections. Writers must update these in their own transaction.
CREATE TABLE IF NOT EXISTS dashboard_grading(
    assessment TEXT NOT NULL, period TEXT NOT NULL REFERENCES academic_periods(id),
    class TEXT NOT NULL REFERENCES classes(id), student TEXT NOT NULL REFERENCES students(id),
    completed INTEGER NOT NULL CHECK(completed IN (0,1)), PRIMARY KEY(assessment,student)
);
CREATE TABLE IF NOT EXISTS grade_scores(
    assessment TEXT NOT NULL, student TEXT NOT NULL, score REAL NOT NULL,
    max_score REAL NOT NULL, coefficient REAL NOT NULL,
    PRIMARY KEY(assessment,student), FOREIGN KEY(assessment,student) REFERENCES dashboard_grading(assessment,student)
);
-- Grade summaries look up one student's scores across assessments.
CREATE INDEX IF NOT EXISTS scores_by_student ON grade_scores(student);
CREATE INDEX IF NOT EXISTS grading_period ON dashboard_grading(period,class);
CREATE TABLE IF NOT EXISTS dashboard_reports(
    id TEXT PRIMARY KEY NOT NULL, period TEXT NOT NULL REFERENCES academic_periods(id),
    student TEXT NOT NULL REFERENCES students(id), published INTEGER NOT NULL CHECK(published IN (0,1))
);
CREATE TABLE IF NOT EXISTS dashboard_incidents(
    id TEXT PRIMARY KEY NOT NULL, class TEXT REFERENCES classes(id), day TEXT NOT NULL,
    open INTEGER NOT NULL CHECK(open IN (0,1)), severe INTEGER NOT NULL CHECK(severe IN (0,1))
);
CREATE TABLE IF NOT EXISTS dashboard_discipline(
    id TEXT PRIMARY KEY NOT NULL, incident TEXT NOT NULL REFERENCES dashboard_incidents(id),
    starts TEXT, ends TEXT
);
CREATE TABLE IF NOT EXISTS dashboard_dues(
    charge TEXT NOT NULL, installment TEXT NOT NULL, year TEXT NOT NULL REFERENCES years(id),
    student TEXT NOT NULL REFERENCES students(id), due TEXT, amount INTEGER NOT NULL CHECK(amount>=0),
    title TEXT NOT NULL, PRIMARY KEY(charge,installment)
);
CREATE TABLE IF NOT EXISTS dashboard_receipts(
    id TEXT PRIMARY KEY NOT NULL, year TEXT NOT NULL REFERENCES years(id),
    received TEXT NOT NULL, amount INTEGER NOT NULL CHECK(amount>=0)
);
CREATE TABLE IF NOT EXISTS dashboard_photo_queue(
    student TEXT PRIMARY KEY NOT NULL REFERENCES students(id)
);
CREATE TABLE IF NOT EXISTS dashboard_events(
    id TEXT PRIMARY KEY NOT NULL, year TEXT NOT NULL REFERENCES years(id),
    period TEXT REFERENCES academic_periods(id), day TEXT NOT NULL, title TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('exam','calendar','holiday'))
);
CREATE UNIQUE INDEX IF NOT EXISTS student_identifier ON students((doc->>'$.identifier'));
CREATE UNIQUE INDEX IF NOT EXISTS guardian_identifier ON guardians((doc->>'$.identifier'));
CREATE TABLE IF NOT EXISTS teachers (
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE
);
CREATE UNIQUE INDEX IF NOT EXISTS teacher_identifier ON teachers((doc->>'$.identifier'));
CREATE TABLE IF NOT EXISTS teacher_assignments (
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    teacher TEXT GENERATED ALWAYS AS (json_extract(doc,'$.teacherId')) STORED NOT NULL REFERENCES teachers(id),
    year TEXT GENERATED ALWAYS AS (json_extract(doc,'$.academicYearId')) STORED NOT NULL REFERENCES years(id),
    class TEXT GENERATED ALWAYS AS (json_extract(doc,'$.classGroupId')) STORED REFERENCES classes(id),
    offering TEXT GENERATED ALWAYS AS (json_extract(doc,'$.classSubjectId')) STORED REFERENCES class_subjects(id),
    CHECK((class IS NULL)<>(offering IS NULL))
);
CREATE INDEX IF NOT EXISTS teacher_year ON teacher_assignments(teacher,year);
-- School-local family projections. Only ready family documents, open
-- feedback slots and reviewed marks may be added to these sources.
CREATE TABLE IF NOT EXISTS family_papers(
    id TEXT PRIMARY KEY NOT NULL, student TEXT NOT NULL REFERENCES students(id), year TEXT NOT NULL REFERENCES years(id)
);
CREATE TABLE IF NOT EXISTS family_feedback_open(
    id TEXT PRIMARY KEY NOT NULL, student TEXT NOT NULL REFERENCES students(id), class TEXT NOT NULL REFERENCES classes(id)
);
CREATE TABLE IF NOT EXISTS family_portraits(
    id TEXT PRIMARY KEY NOT NULL, student TEXT NOT NULL REFERENCES students(id), status TEXT NOT NULL, created TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS family_marks(
    assessment TEXT NOT NULL, student TEXT NOT NULL REFERENCES students(id), year TEXT NOT NULL REFERENCES years(id),
    PRIMARY KEY(assessment,student)
);
CREATE TABLE IF NOT EXISTS assessment_events(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    class TEXT GENERATED ALWAYS AS (json_extract(doc,'$.classGroupId')) STORED NOT NULL REFERENCES classes(id)
);
CREATE VIEW IF NOT EXISTS participation_windows AS
    SELECT placement,offering,julianday(doc->>'$.enrolledAt') AS starts,
           coalesce(julianday(doc->>'$.endedAt'),1e99) AS ends
    FROM subject_enrollments WHERE doc->>'$.deletedAt' IS NULL AND doc->>'$.scope'='annual'
    UNION ALL
    SELECT p.placement,p.offering,max(julianday(p.doc->>'$.enrolledAt'),julianday(w.value->>'$.startsAt'),julianday(w.value->>'$.activatedAt')),
        min(coalesce(julianday(p.doc->>'$.endedAt'),1e99),julianday(w.value->>'$.endsAt'))
    FROM subject_enrollments p JOIN json_each(p.doc,'$.periods') w
    WHERE p.doc->>'$.deletedAt' IS NULL AND p.doc->>'$.scope'='periods';
CREATE UNIQUE INDEX IF NOT EXISTS staff_identifier ON staff_members((doc->>'$.identifier'));
CREATE TABLE IF NOT EXISTS staff_assignments(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    staff TEXT GENERATED ALWAYS AS (json_extract(doc,'$.staffId')) STORED NOT NULL REFERENCES staff_members(id),
    year TEXT GENERATED ALWAYS AS (json_extract(doc,'$.academicYearId')) STORED NOT NULL REFERENCES years(id),
    class TEXT GENERATED ALWAYS AS (json_extract(doc,'$.classGroupId')) STORED REFERENCES classes(id),
    offering TEXT GENERATED ALWAYS AS (json_extract(doc,'$.classSubjectId')) STORED REFERENCES class_subjects(id),
    lesson TEXT GENERATED ALWAYS AS (json_extract(doc,'$.lessonSessionId')) STORED REFERENCES lessons(id),
    assessment TEXT GENERATED ALWAYS AS (doc->>'$.assessmentId') STORED REFERENCES assessment_events(id),
    CHECK((class IS NOT NULL)+(offering IS NOT NULL)+(lesson IS NOT NULL)+(assessment IS NOT NULL)=1)
);
CREATE INDEX IF NOT EXISTS staff_assignment_year ON staff_assignments(staff,year);
CREATE TABLE IF NOT EXISTS push_devices(
 subject TEXT NOT NULL,provider TEXT NOT NULL,app TEXT NOT NULL,installation TEXT NOT NULL,
 profile TEXT NOT NULL,token TEXT NOT NULL,updated TEXT NOT NULL,
 PRIMARY KEY(subject,provider,app,installation)
);
CREATE TABLE IF NOT EXISTS ownership_receipts (
    request_id TEXT NOT NULL,subject TEXT NOT NULL,digest TEXT NOT NULL,decision TEXT NOT NULL,
    PRIMARY KEY(subject,request_id)
);
CREATE TABLE IF NOT EXISTS profile_invitations(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    kind TEXT GENERATED ALWAYS AS (doc->>'$.kind') STORED NOT NULL,
    target TEXT GENERATED ALWAYS AS (doc->>'$.targetId') STORED NOT NULL,
    status TEXT GENERATED ALWAYS AS (doc->>'$.status') STORED NOT NULL,
    digest TEXT NOT NULL UNIQUE, envelope TEXT, contact TEXT NOT NULL,revision INTEGER NOT NULL DEFAULT 1,
    dirty INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE IF NOT EXISTS invitation_locales(
    id TEXT PRIMARY KEY REFERENCES profile_invitations(id) ON DELETE CASCADE,
    locale TEXT NOT NULL CHECK(locale IN ('fr','en'))
);
CREATE UNIQUE INDEX IF NOT EXISTS pending_profile_invitation ON profile_invitations(kind,target) WHERE status='pending';
CREATE INDEX IF NOT EXISTS invitation_target ON profile_invitations(kind,target);
CREATE INDEX IF NOT EXISTS invitation_dirty ON profile_invitations(dirty);
CREATE TABLE IF NOT EXISTS school_origin(slot INTEGER PRIMARY KEY CHECK(slot=1), reservation TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS provisioning_receipts(
    subject TEXT NOT NULL,request TEXT NOT NULL,digest TEXT NOT NULL,result TEXT NOT NULL CHECK(json_valid(result)),
    PRIMARY KEY(subject,request)
);
CREATE TABLE IF NOT EXISTS permission_profiles(
    id TEXT PRIMARY KEY, source TEXT NOT NULL UNIQUE, doc TEXT NOT NULL CHECK(json_valid(doc))
);
CREATE TABLE IF NOT EXISTS permission_bindings(
    id TEXT PRIMARY KEY, staff TEXT NOT NULL REFERENCES staff_members(id) ON DELETE CASCADE,
    year TEXT NOT NULL REFERENCES years(id), profile TEXT NOT NULL REFERENCES permission_profiles(id) ON DELETE CASCADE,
    doc TEXT NOT NULL CHECK(json_valid(doc)), UNIQUE(staff,year,profile)
);
CREATE TABLE IF NOT EXISTS permission_manuals(
    id TEXT PRIMARY KEY, staff TEXT NOT NULL REFERENCES staff_members(id) ON DELETE CASCADE,
    year TEXT NOT NULL REFERENCES years(id), doc TEXT NOT NULL CHECK(json_valid(doc))
);
CREATE INDEX IF NOT EXISTS permission_manual_staff_year ON permission_manuals(staff,year);
CREATE TABLE IF NOT EXISTS permission_defaults(
    id TEXT PRIMARY KEY, staff TEXT NOT NULL REFERENCES staff_members(id) ON DELETE CASCADE,
    year TEXT NOT NULL REFERENCES years(id), doc TEXT NOT NULL CHECK(json_valid(doc)), UNIQUE(staff,year)
);
CREATE TABLE IF NOT EXISTS permission_assignments(
    id TEXT PRIMARY KEY, staff TEXT NOT NULL REFERENCES staff_members(id) ON DELETE CASCADE,
    year TEXT NOT NULL REFERENCES years(id), permission TEXT NOT NULL, status TEXT NOT NULL,
    doc TEXT NOT NULL CHECK(json_valid(doc))
);
CREATE INDEX IF NOT EXISTS permission_staff_year ON permission_assignments(staff,year);
CREATE TABLE IF NOT EXISTS academic_disciplines(
    doc TEXT NOT NULL CHECK(json_valid(doc)),id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS subject_categories(
    doc TEXT NOT NULL CHECK(json_valid(doc)),id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS grade_scales(
    doc TEXT NOT NULL CHECK(json_valid(doc)),id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS report_modules(
    doc TEXT NOT NULL CHECK(json_valid(doc)),id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS subject_matters(
    doc TEXT NOT NULL CHECK(json_valid(doc)),id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS class_subject_matters(
    doc TEXT NOT NULL CHECK(json_valid(doc)),id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL
);
CREATE INDEX IF NOT EXISTS chapter_subject ON subject_matters((doc->>'$.subjectId'));
CREATE UNIQUE INDEX IF NOT EXISTS offering_chapter ON class_subject_matters((doc->>'$.classSubjectId'),(doc->>'$.subjectMatterId'));
CREATE TABLE IF NOT EXISTS class_subject_progress(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL,
    lesson TEXT GENERATED ALWAYS AS (doc->>'$.lessonSessionId') STORED NOT NULL REFERENCES lessons(id),
    link TEXT GENERATED ALWAYS AS (doc->>'$.classSubjectMatterId') STORED NOT NULL REFERENCES class_subject_matters(id),
    UNIQUE(lesson,link)
);
CREATE INDEX IF NOT EXISTS progress_by_link ON class_subject_progress(link,lesson);
CREATE TABLE IF NOT EXISTS teacher_workflow_states(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    workflow TEXT GENERATED ALWAYS AS (doc->>'$.workflow') STORED NOT NULL,
    target TEXT GENERATED ALWAYS AS (doc->>'$.targetId') STORED NOT NULL,
    UNIQUE(workflow,target)
);
CREATE TABLE IF NOT EXISTS teacher_corrections(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    snapshot TEXT NOT NULL CHECK(json_valid(snapshot)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL,
    workflow TEXT GENERATED ALWAYS AS (doc->>'$.workflow') STORED NOT NULL,
    target TEXT GENERATED ALWAYS AS (doc->>'$.targetId') STORED NOT NULL,
    class TEXT GENERATED ALWAYS AS (doc->>'$.classGroupId') STORED NOT NULL REFERENCES classes(id),
    created TEXT GENERATED ALWAYS AS (doc->>'$.createdAt') STORED NOT NULL
);
CREATE INDEX IF NOT EXISTS corrections_class ON teacher_corrections(workflow,class,created,id);
CREATE INDEX IF NOT EXISTS corrections_target ON teacher_corrections(workflow,target,created,id);
CREATE UNIQUE INDEX IF NOT EXISTS corrections_pending ON teacher_corrections(workflow,target) WHERE doc->>'$.status'='pending';
CREATE TABLE IF NOT EXISTS incidents(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL,
 class TEXT GENERATED ALWAYS AS (doc->>'$.classGroupId') STORED REFERENCES classes(id),
 lesson TEXT GENERATED ALWAYS AS (doc->>'$.lessonSessionId') STORED REFERENCES lessons(id),
 reporter TEXT GENERATED ALWAYS AS (doc->>'$.reporterId') STORED NOT NULL,
 occurred TEXT GENERATED ALWAYS AS (doc->>'$.date') STORED NOT NULL
);
CREATE INDEX IF NOT EXISTS authored_incidents ON incidents(class,reporter,occurred DESC,id DESC);
CREATE TABLE IF NOT EXISTS incident_participants(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL,
 incident TEXT GENERATED ALWAYS AS (doc->>'$.incidentId') STORED NOT NULL REFERENCES incidents(id),
 student TEXT GENERATED ALWAYS AS (doc->>'$.studentId') STORED NOT NULL REFERENCES students(id),
 UNIQUE(incident,student)
);
CREATE INDEX IF NOT EXISTS participant_incidents ON incident_participants(student,incident);
CREATE TABLE IF NOT EXISTS disciplinary_actions(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS applied_discipline(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL,
 incident TEXT GENERATED ALWAYS AS (doc->>'$.incidentId') STORED NOT NULL REFERENCES incidents(id),
 student TEXT GENERATED ALWAYS AS (doc->>'$.studentId') STORED NOT NULL REFERENCES students(id),
 action TEXT GENERATED ALWAYS AS (doc->>'$.disciplinaryActionId') STORED NOT NULL REFERENCES disciplinary_actions(id)
);
CREATE INDEX IF NOT EXISTS discipline_by_incident ON applied_discipline(incident,student);
CREATE INDEX IF NOT EXISTS discipline_catalog_usage ON applied_discipline(action);
CREATE INDEX IF NOT EXISTS assessments_period ON assessment_events(class,(doc->>'$.periodId'));
CREATE INDEX IF NOT EXISTS assessments_lesson ON assessment_events((doc->>'$.lessonSessionId'));
CREATE TABLE IF NOT EXISTS assessment_results(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL,
    assessment TEXT GENERATED ALWAYS AS (doc->>'$.assessmentId') STORED NOT NULL REFERENCES assessment_events(id),
    student TEXT GENERATED ALWAYS AS (doc->>'$.studentId') STORED NOT NULL REFERENCES students(id),
    UNIQUE(assessment,student)
);
CREATE INDEX IF NOT EXISTS results_by_student ON assessment_results(student,assessment);
CREATE TABLE IF NOT EXISTS marks_corrections(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL,
    assessment TEXT GENERATED ALWAYS AS (doc->>'$.assessmentId') STORED NOT NULL REFERENCES assessment_events(id)
);
CREATE INDEX IF NOT EXISTS review_by_assessment ON marks_corrections(assessment,(doc->>'$.createdAt'));
CREATE TABLE IF NOT EXISTS report_cards(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL,
    student TEXT GENERATED ALWAYS AS (doc->>'$.studentId') STORED NOT NULL REFERENCES students(id),
    period TEXT GENERATED ALWAYS AS (doc->>'$.periodId') STORED NOT NULL REFERENCES academic_periods(id),
    class TEXT GENERATED ALWAYS AS (doc->>'$.classGroupId') STORED NOT NULL REFERENCES classes(id),
    UNIQUE(student,period)
);
CREATE INDEX IF NOT EXISTS reports_by_class ON report_cards(class,period);
CREATE TABLE IF NOT EXISTS report_replacements(
    issuance TEXT PRIMARY KEY NOT NULL,
    report TEXT NOT NULL REFERENCES report_cards(id),
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    requested TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN('requested','ready','failed'))
);
CREATE UNIQUE INDEX IF NOT EXISTS report_pending ON report_replacements(report) WHERE status='requested';
CREATE TABLE IF NOT EXISTS attachment_uploads(
 id TEXT PRIMARY KEY NOT NULL, doc TEXT NOT NULL CHECK(json_valid(doc)),
 expires TEXT GENERATED ALWAYS AS (doc->>'$.expiresAt') STORED NOT NULL
);
CREATE TABLE IF NOT EXISTS attachments(
 id TEXT PRIMARY KEY NOT NULL, doc TEXT NOT NULL CHECK(json_valid(doc)),
 storage_key TEXT GENERATED ALWAYS AS (doc->>'$.storageKey') STORED NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS photo_submissions(
 id TEXT PRIMARY KEY NOT NULL, doc TEXT NOT NULL CHECK(json_valid(doc)),
 student TEXT GENERATED ALWAYS AS (doc->>'$.studentId') STORED NOT NULL REFERENCES students(id),
 attachment TEXT GENERATED ALWAYS AS (doc->>'$.attachmentId') STORED NOT NULL REFERENCES attachments(id),
 status TEXT GENERATED ALWAYS AS (doc->>'$.status') STORED NOT NULL,
 updated TEXT GENERATED ALWAYS AS (doc->>'$.updatedAt') STORED NOT NULL
);
CREATE INDEX IF NOT EXISTS photo_history ON photo_submissions(student,updated DESC,id DESC);
CREATE UNIQUE INDEX IF NOT EXISTS one_open_photo ON photo_submissions(student) WHERE status='pending';
CREATE TABLE IF NOT EXISTS detached_files(id TEXT PRIMARY KEY NOT NULL,purge_after TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS document_numbers(kind TEXT NOT NULL,year TEXT NOT NULL,n INTEGER NOT NULL,PRIMARY KEY(kind,year));
CREATE TABLE IF NOT EXISTS documents(
 id TEXT PRIMARY KEY NOT NULL, doc TEXT NOT NULL CHECK(json_valid(doc)),
 state TEXT GENERATED ALWAYS AS (doc->>'$.projection.status') STORED NOT NULL,
 lease TEXT GENERATED ALWAYS AS (doc->>'$.lease') STORED
);
CREATE INDEX IF NOT EXISTS document_jobs ON documents(state,lease);
CREATE TABLE IF NOT EXISTS calendar_events(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    year TEXT GENERATED ALWAYS AS (doc->>'$.academicYearId') STORED NOT NULL REFERENCES years(id)
);
CREATE INDEX IF NOT EXISTS calendar_by_year ON calendar_events(year,id);
CREATE TABLE IF NOT EXISTS student_notes(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    student TEXT GENERATED ALWAYS AS (doc->>'$.studentId') STORED NOT NULL REFERENCES students(id),
    author TEXT GENERATED ALWAYS AS (doc->>'$.authorStaffId') STORED NOT NULL REFERENCES staff_members(id)
);
CREATE INDEX IF NOT EXISTS notes_by_student ON student_notes(student,id);
CREATE INDEX IF NOT EXISTS notes_by_author ON student_notes(author);
CREATE TABLE IF NOT EXISTS student_health(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    student TEXT GENERATED ALWAYS AS (doc->>'$.studentId') STORED NOT NULL UNIQUE REFERENCES students(id)
);
CREATE TABLE IF NOT EXISTS feedback_forms(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE
);
CREATE UNIQUE INDEX IF NOT EXISTS feedback_default ON feedback_forms((doc->>'$.isDefault')) WHERE doc->>'$.isDefault'=1;
CREATE TABLE IF NOT EXISTS feedback_rounds(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
 template TEXT GENERATED ALWAYS AS (doc->>'$.templateId') STORED NOT NULL REFERENCES feedback_forms(id)
);
CREATE TABLE IF NOT EXISTS feedback_targets(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
 campaign TEXT GENERATED ALWAYS AS (doc->>'$.campaignId') STORED NOT NULL REFERENCES feedback_rounds(id),
 class TEXT GENERATED ALWAYS AS (doc->>'$.classGroupId') STORED NOT NULL REFERENCES classes(id)
);
CREATE INDEX IF NOT EXISTS feedback_by_round ON feedback_targets(campaign);
CREATE TABLE IF NOT EXISTS feedback_slots(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
 campaign TEXT GENERATED ALWAYS AS (doc->>'$.campaignId') STORED NOT NULL REFERENCES feedback_rounds(id),
 target TEXT GENERATED ALWAYS AS (doc->>'$.targetId') STORED NOT NULL REFERENCES feedback_targets(id),
 student TEXT GENERATED ALWAYS AS (doc->>'$.studentId') STORED NOT NULL REFERENCES students(id),
 UNIQUE(target,student)
);
CREATE INDEX IF NOT EXISTS feedback_eligibility ON feedback_slots(campaign,student);
CREATE TABLE IF NOT EXISTS feedback_responses(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 slot TEXT GENERATED ALWAYS AS (doc->>'$.slotId') STORED NOT NULL UNIQUE REFERENCES feedback_slots(id),
 target TEXT GENERATED ALWAYS AS (doc->>'$.targetId') STORED NOT NULL REFERENCES feedback_targets(id)
);
CREATE INDEX IF NOT EXISTS feedback_by_target ON feedback_responses(target);
CREATE TABLE IF NOT EXISTS feedback_snapshots(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 target TEXT GENERATED ALWAYS AS (doc->>'$.targetId') STORED NOT NULL UNIQUE REFERENCES feedback_targets(id)
);
CREATE TABLE IF NOT EXISTS feedback_comment_audit(
 actor TEXT NOT NULL, subject TEXT NOT NULL, target TEXT NOT NULL REFERENCES feedback_targets(id), recorded TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS feedback_outbox(
 campaign TEXT NOT NULL REFERENCES feedback_rounds(id), event TEXT NOT NULL,
 recorded TEXT NOT NULL, processed_at TEXT, PRIMARY KEY(campaign,event)
);
CREATE TABLE IF NOT EXISTS staff_roles(
 doc TEXT NOT NULL CHECK(json_valid(doc)),id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS teacher_annual_profiles(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
 teacher TEXT GENERATED ALWAYS AS (doc->>'$.teacherId') STORED NOT NULL REFERENCES teachers(id),
 year TEXT GENERATED ALWAYS AS (doc->>'$.academicYearId') STORED NOT NULL REFERENCES years(id),
 UNIQUE(teacher,year)
);
CREATE TABLE IF NOT EXISTS schedules(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    class TEXT GENERATED ALWAYS AS (doc->>'$.classGroupId') STORED NOT NULL REFERENCES classes(id),
    offering TEXT GENERATED ALWAYS AS (doc->>'$.classSubjectId') STORED NOT NULL REFERENCES class_subjects(id)
);
CREATE INDEX IF NOT EXISTS schedules_by_class ON schedules(class,offering);
CREATE INDEX IF NOT EXISTS lessons_by_schedule ON lessons((doc->>'$.scheduleId'));
CREATE TABLE IF NOT EXISTS teacher_absences(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    teacher TEXT GENERATED ALWAYS AS (doc->>'$.teacherId') STORED NOT NULL REFERENCES teachers(id),
    year TEXT GENERATED ALWAYS AS (doc->>'$.academicYearId') STORED NOT NULL REFERENCES years(id)
);
CREATE INDEX IF NOT EXISTS absence_by_teacher ON teacher_absences(teacher,year);
CREATE TABLE IF NOT EXISTS school_resources(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS resource_allocations(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    resource TEXT GENERATED ALWAYS AS (doc->>'$.resourceId') STORED NOT NULL REFERENCES school_resources(id),
    class TEXT GENERATED ALWAYS AS (doc->>'$.classGroupId') STORED REFERENCES classes(id),
    lesson TEXT GENERATED ALWAYS AS (doc->>'$.lessonSessionId') STORED REFERENCES lessons(id),
    assessment TEXT GENERATED ALWAYS AS (doc->>'$.assessmentId') STORED REFERENCES assessment_events(id),
    CHECK ((class IS NOT NULL)+(assessment IS NOT NULL)+(lesson IS NOT NULL)=1)
);
CREATE INDEX IF NOT EXISTS allocations_by_resource ON resource_allocations(resource);

CREATE INDEX IF NOT EXISTS command_outbox_pending ON command_outbox(event) WHERE processed_at IS NULL;
CREATE TABLE IF NOT EXISTS reminder_changes(
 event TEXT NOT NULL,resource TEXT NOT NULL,PRIMARY KEY(event,resource)
);
CREATE TABLE IF NOT EXISTS school_changes(
 serial INTEGER PRIMARY KEY AUTOINCREMENT,kind TEXT NOT NULL,resource TEXT NOT NULL,
 payload TEXT CHECK(json_valid(payload)), UNIQUE(kind,resource)
);
CREATE TABLE IF NOT EXISTS school_activity(day TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS school_failures(
 id TEXT PRIMARY KEY, source TEXT NOT NULL UNIQUE CHECK(json_valid(source))
);
CREATE TABLE IF NOT EXISTS object_cleanup(
 key TEXT PRIMARY KEY, after TEXT NOT NULL, retired TEXT
);
CREATE INDEX IF NOT EXISTS object_cleanup_time ON object_cleanup(after,key);
