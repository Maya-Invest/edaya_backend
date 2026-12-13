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

-- Whole-year reads use json_extract. Profile queries use ->> so they seek
-- by student or class instead of reading an entire enrollment year.
CREATE INDEX IF NOT EXISTS enrollments_by_year ON enrollments(json_extract(doc,'$.academicYearId'),id);
