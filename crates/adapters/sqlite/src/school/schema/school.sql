CREATE TABLE IF NOT EXISTS school (slot INTEGER PRIMARY KEY CHECK(slot=1), doc TEXT NOT NULL CHECK(json_valid(doc)), school_id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL);
CREATE TABLE IF NOT EXISTS years (
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE
);
CREATE UNIQUE INDEX IF NOT EXISTS published_year ON years(json_extract(doc,'$.status'))
    WHERE json_extract(doc,'$.status')='published';
CREATE TABLE IF NOT EXISTS profiles (
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    subject TEXT GENERATED ALWAYS AS (json_extract(doc,'$.subjectId')) STORED NOT NULL,
    kind TEXT GENERATED ALWAYS AS (json_extract(doc,'$.kind')) STORED NOT NULL,
    actor TEXT GENERATED ALWAYS AS (json_extract(doc,'$.actorId')) STORED NOT NULL,
    UNIQUE(subject,kind,actor)
);
CREATE TABLE IF NOT EXISTS classes (
    label_key TEXT NOT NULL,
    id_key TEXT NOT NULL,
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    year TEXT GENERATED ALWAYS AS (json_extract(doc,'$.academicYearId')) STORED NOT NULL REFERENCES years(id)
);
