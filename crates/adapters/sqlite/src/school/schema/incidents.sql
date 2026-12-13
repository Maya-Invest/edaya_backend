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

CREATE INDEX IF NOT EXISTS incidents_by_reporter ON incidents(reporter);
CREATE INDEX IF NOT EXISTS incidents_by_resolver ON incidents(doc->>'$.resolvedByStaffId')
    WHERE doc->>'$.resolvedByStaffId' IS NOT NULL;
CREATE INDEX IF NOT EXISTS discipline_by_staff ON applied_discipline(doc->>'$.assignedByStaffId')
    WHERE doc->>'$.assignedByStaffId' IS NOT NULL;
