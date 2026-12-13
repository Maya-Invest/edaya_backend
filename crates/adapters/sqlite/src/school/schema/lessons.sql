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

CREATE INDEX IF NOT EXISTS lessons_by_offering_time ON lessons(doc->>'$.classSubjectId', julianday(doc->>'$.startsAt'));
CREATE INDEX IF NOT EXISTS lessons_by_end ON lessons(julianday(doc->>'$.endsAt'),julianday(doc->>'$.startsAt'));

-- Annual selections without periods cannot refer to an individual period.
CREATE INDEX IF NOT EXISTS enrollment_periods ON subject_enrollments(json_array_length(doc,'$.periods'))
    WHERE json_array_length(doc,'$.periods')>0;

-- Logbooks use the stored timestamp and ID for their cursor, unlike the
-- scheduling window which compares instants.
CREATE INDEX IF NOT EXISTS lesson_logbook ON lessons(
    doc->>'$.classSubjectId',class,doc->>'$.schoolId',doc->>'$.startsAt' DESC,id DESC
);
