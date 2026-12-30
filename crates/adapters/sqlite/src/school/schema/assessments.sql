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

-- Keep grade work ordered by id after a transfer. Older revisions can omit scope fields.
CREATE INDEX IF NOT EXISTS reports_by_current_grade ON report_cards(
    coalesce(doc->>'$.revisedDraft.gradeLevelId',doc->>'$.gradeLevelId'),
    coalesce(doc->>'$.revisedDraft.academicYearId',doc->>'$.academicYearId'),id
);
CREATE INDEX IF NOT EXISTS reports_by_current_class ON report_cards(
    coalesce(doc->>'$.revisedDraft.classGroupId',class),id
);
