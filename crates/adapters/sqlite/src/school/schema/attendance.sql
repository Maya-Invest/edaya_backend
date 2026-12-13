CREATE TABLE IF NOT EXISTS attendance_sheets(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    class TEXT GENERATED ALWAYS AS (json_extract(doc,'$.classGroupId')) STORED NOT NULL REFERENCES classes(id),
    day TEXT GENERATED ALWAYS AS (json_extract(doc,'$.date')) STORED NOT NULL,
    kind TEXT GENERATED ALWAYS AS (json_extract(doc,'$.kind')) STORED NOT NULL
);
CREATE INDEX IF NOT EXISTS daily_sheets ON attendance_sheets(class,kind,day);
CREATE TABLE IF NOT EXISTS attendance_marks(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    sheet TEXT GENERATED ALWAYS AS (json_extract(doc,'$.sheetId')) STORED NOT NULL REFERENCES attendance_sheets(id),
    student TEXT GENERATED ALWAYS AS (json_extract(doc,'$.studentId')) STORED NOT NULL REFERENCES students(id),
    UNIQUE(sheet,student)
);
CREATE INDEX IF NOT EXISTS student_attendance ON attendance_marks(student,sheet);
CREATE INDEX IF NOT EXISTS pending_justifications ON attendance_marks(sheet)
    WHERE doc->>'$.justificationStatus'='pending';

CREATE INDEX IF NOT EXISTS attendance_by_lesson ON attendance_sheets(doc->>'$.lessonSessionId')
    WHERE doc->>'$.lessonSessionId' IS NOT NULL;
