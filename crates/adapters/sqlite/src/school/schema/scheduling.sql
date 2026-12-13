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
