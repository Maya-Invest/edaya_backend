CREATE TABLE IF NOT EXISTS guardians (
    search_key TEXT NOT NULL DEFAULT '',
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS guardian_links (
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    guardian TEXT GENERATED ALWAYS AS (json_extract(doc,'$.guardianId')) STORED NOT NULL REFERENCES guardians(id),
    student TEXT GENERATED ALWAYS AS (json_extract(doc,'$.studentId')) STORED NOT NULL REFERENCES students(id),
    priority INTEGER GENERATED ALWAYS AS (json_extract(doc,'$.emergencyContactPriority')) STORED CHECK(priority>0),
    UNIQUE(student,priority),
    UNIQUE (guardian, student)
);
CREATE TABLE IF NOT EXISTS mark_history (
    mark TEXT NOT NULL REFERENCES attendance_marks(id),
    version INTEGER NOT NULL CHECK(version>0),
    action TEXT NOT NULL,
    subject TEXT NOT NULL,
    recorded_at TEXT NOT NULL,
    payload TEXT NOT NULL CHECK(json_valid(payload)),
    PRIMARY KEY(mark,version)
);

CREATE TABLE IF NOT EXISTS staff_members(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE
);

CREATE INDEX IF NOT EXISTS staff_by_role ON staff_members(doc->>'$.profileRole');
