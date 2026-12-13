CREATE TABLE IF NOT EXISTS teacher_workflow_states(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    workflow TEXT GENERATED ALWAYS AS (doc->>'$.workflow') STORED NOT NULL,
    target TEXT GENERATED ALWAYS AS (doc->>'$.targetId') STORED NOT NULL,
    UNIQUE(workflow,target)
);
CREATE TABLE IF NOT EXISTS teacher_corrections(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    snapshot TEXT NOT NULL CHECK(json_valid(snapshot)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL,
    workflow TEXT GENERATED ALWAYS AS (doc->>'$.workflow') STORED NOT NULL,
    target TEXT GENERATED ALWAYS AS (doc->>'$.targetId') STORED NOT NULL,
    class TEXT GENERATED ALWAYS AS (doc->>'$.classGroupId') STORED NOT NULL REFERENCES classes(id),
    created TEXT GENERATED ALWAYS AS (doc->>'$.createdAt') STORED NOT NULL
);
CREATE INDEX IF NOT EXISTS corrections_class ON teacher_corrections(workflow,class,created,id);
CREATE INDEX IF NOT EXISTS corrections_target ON teacher_corrections(workflow,target,created,id);
CREATE UNIQUE INDEX IF NOT EXISTS corrections_pending ON teacher_corrections(workflow,target) WHERE doc->>'$.status'='pending';
