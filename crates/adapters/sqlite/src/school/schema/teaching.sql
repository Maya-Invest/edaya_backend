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
