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
