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

CREATE INDEX IF NOT EXISTS events_by_class ON calendar_events(doc->>'$.scopeId') WHERE doc->>'$.scopeKind'='class_group';
