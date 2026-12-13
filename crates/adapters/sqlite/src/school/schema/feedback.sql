CREATE TABLE IF NOT EXISTS feedback_forms(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE
);
CREATE UNIQUE INDEX IF NOT EXISTS feedback_default ON feedback_forms((doc->>'$.isDefault')) WHERE doc->>'$.isDefault'=1;
CREATE TABLE IF NOT EXISTS feedback_rounds(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
 template TEXT GENERATED ALWAYS AS (doc->>'$.templateId') STORED NOT NULL REFERENCES feedback_forms(id)
);
CREATE TABLE IF NOT EXISTS feedback_targets(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
 campaign TEXT GENERATED ALWAYS AS (doc->>'$.campaignId') STORED NOT NULL REFERENCES feedback_rounds(id),
 class TEXT GENERATED ALWAYS AS (doc->>'$.classGroupId') STORED NOT NULL REFERENCES classes(id)
);
CREATE INDEX IF NOT EXISTS feedback_by_round ON feedback_targets(campaign);
CREATE TABLE IF NOT EXISTS feedback_slots(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
 campaign TEXT GENERATED ALWAYS AS (doc->>'$.campaignId') STORED NOT NULL REFERENCES feedback_rounds(id),
 target TEXT GENERATED ALWAYS AS (doc->>'$.targetId') STORED NOT NULL REFERENCES feedback_targets(id),
 student TEXT GENERATED ALWAYS AS (doc->>'$.studentId') STORED NOT NULL REFERENCES students(id),
 UNIQUE(target,student)
);
CREATE INDEX IF NOT EXISTS feedback_eligibility ON feedback_slots(campaign,student);
CREATE TABLE IF NOT EXISTS feedback_responses(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 slot TEXT GENERATED ALWAYS AS (doc->>'$.slotId') STORED NOT NULL UNIQUE REFERENCES feedback_slots(id),
 target TEXT GENERATED ALWAYS AS (doc->>'$.targetId') STORED NOT NULL REFERENCES feedback_targets(id)
);
CREATE INDEX IF NOT EXISTS feedback_by_target ON feedback_responses(target);
CREATE TABLE IF NOT EXISTS feedback_snapshots(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 target TEXT GENERATED ALWAYS AS (doc->>'$.targetId') STORED NOT NULL UNIQUE REFERENCES feedback_targets(id)
);
CREATE TABLE IF NOT EXISTS feedback_comment_audit(
 actor TEXT NOT NULL, subject TEXT NOT NULL, target TEXT NOT NULL REFERENCES feedback_targets(id), recorded TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS feedback_outbox(
 campaign TEXT NOT NULL REFERENCES feedback_rounds(id), event TEXT NOT NULL,
 recorded TEXT NOT NULL, processed_at TEXT, PRIMARY KEY(campaign,event)
);

CREATE INDEX IF NOT EXISTS feedback_by_period ON feedback_rounds(doc->>'$.periodId');
CREATE INDEX IF NOT EXISTS feedback_by_year ON feedback_rounds(doc->>'$.academicYearId');
CREATE INDEX IF NOT EXISTS feedback_by_teacher ON feedback_targets(doc->>'$.teacherId');
CREATE INDEX IF NOT EXISTS feedback_by_time ON feedback_rounds(doc->>'$.createdAt' DESC,id DESC);
CREATE INDEX IF NOT EXISTS pending_feedback ON feedback_outbox(processed_at) WHERE processed_at IS NULL;
