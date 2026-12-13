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
