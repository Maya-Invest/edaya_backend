-- School-local projections. Writers must update these in their own transaction.
CREATE TABLE IF NOT EXISTS dashboard_grading(
    assessment TEXT NOT NULL, period TEXT NOT NULL REFERENCES academic_periods(id),
    class TEXT NOT NULL REFERENCES classes(id), student TEXT NOT NULL REFERENCES students(id),
    completed INTEGER NOT NULL CHECK(completed IN (0,1)), PRIMARY KEY(assessment,student)
);
CREATE TABLE IF NOT EXISTS grade_scores(
    assessment TEXT NOT NULL, student TEXT NOT NULL, score REAL NOT NULL,
    max_score REAL NOT NULL, coefficient REAL NOT NULL,
    PRIMARY KEY(assessment,student), FOREIGN KEY(assessment,student) REFERENCES dashboard_grading(assessment,student)
);
-- Grade summaries look up one student's scores across assessments.
CREATE INDEX IF NOT EXISTS scores_by_student ON grade_scores(student);
CREATE INDEX IF NOT EXISTS grading_period ON dashboard_grading(period,class);
CREATE TABLE IF NOT EXISTS dashboard_reports(
    id TEXT PRIMARY KEY NOT NULL, period TEXT NOT NULL REFERENCES academic_periods(id),
    student TEXT NOT NULL REFERENCES students(id), published INTEGER NOT NULL CHECK(published IN (0,1))
);
CREATE TABLE IF NOT EXISTS dashboard_incidents(
    id TEXT PRIMARY KEY NOT NULL, class TEXT REFERENCES classes(id), day TEXT NOT NULL,
    open INTEGER NOT NULL CHECK(open IN (0,1)), severe INTEGER NOT NULL CHECK(severe IN (0,1))
);
CREATE TABLE IF NOT EXISTS dashboard_discipline(
    id TEXT PRIMARY KEY NOT NULL, incident TEXT NOT NULL REFERENCES dashboard_incidents(id),
    starts TEXT, ends TEXT
);
CREATE TABLE IF NOT EXISTS dashboard_dues(
    charge TEXT NOT NULL, installment TEXT NOT NULL, year TEXT NOT NULL REFERENCES years(id),
    student TEXT NOT NULL REFERENCES students(id), due TEXT, amount INTEGER NOT NULL CHECK(amount>=0),
    title TEXT NOT NULL, PRIMARY KEY(charge,installment)
);
CREATE TABLE IF NOT EXISTS dashboard_receipts(
    id TEXT PRIMARY KEY NOT NULL, year TEXT NOT NULL REFERENCES years(id),
    received TEXT NOT NULL, amount INTEGER NOT NULL CHECK(amount>=0)
);
CREATE TABLE IF NOT EXISTS dashboard_photo_queue(
    student TEXT PRIMARY KEY NOT NULL REFERENCES students(id)
);
CREATE TABLE IF NOT EXISTS dashboard_events(
    id TEXT PRIMARY KEY NOT NULL, year TEXT NOT NULL REFERENCES years(id),
    period TEXT REFERENCES academic_periods(id), day TEXT NOT NULL, title TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('exam','calendar','holiday'))
);
CREATE UNIQUE INDEX IF NOT EXISTS student_identifier ON students((doc->>'$.identifier'));
CREATE UNIQUE INDEX IF NOT EXISTS guardian_identifier ON guardians((doc->>'$.identifier'));
