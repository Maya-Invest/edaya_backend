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
