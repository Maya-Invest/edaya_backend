CREATE TABLE IF NOT EXISTS academic_disciplines(
    doc TEXT NOT NULL CHECK(json_valid(doc)),id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS subject_categories(
    doc TEXT NOT NULL CHECK(json_valid(doc)),id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS grade_scales(
    doc TEXT NOT NULL CHECK(json_valid(doc)),id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS report_modules(
    doc TEXT NOT NULL CHECK(json_valid(doc)),id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS subject_matters(
    doc TEXT NOT NULL CHECK(json_valid(doc)),id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS class_subject_matters(
    doc TEXT NOT NULL CHECK(json_valid(doc)),id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL
);
CREATE INDEX IF NOT EXISTS chapter_subject ON subject_matters((doc->>'$.subjectId'));
CREATE UNIQUE INDEX IF NOT EXISTS offering_chapter ON class_subject_matters((doc->>'$.classSubjectId'),(doc->>'$.subjectMatterId'));
CREATE TABLE IF NOT EXISTS class_subject_progress(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL,
    lesson TEXT GENERATED ALWAYS AS (doc->>'$.lessonSessionId') STORED NOT NULL REFERENCES lessons(id),
    link TEXT GENERATED ALWAYS AS (doc->>'$.classSubjectMatterId') STORED NOT NULL REFERENCES class_subject_matters(id),
    UNIQUE(lesson,link)
);
CREATE INDEX IF NOT EXISTS progress_by_link ON class_subject_progress(link,lesson);

CREATE INDEX IF NOT EXISTS classes_by_grade ON classes(doc->>'$.gradeLevelId',year);
CREATE INDEX IF NOT EXISTS subjects_by_grade ON subjects(doc->>'$.gradeLevelId');
CREATE INDEX IF NOT EXISTS subjects_by_category ON subjects(doc->>'$.categoryId') WHERE doc->>'$.categoryId' IS NOT NULL;
CREATE INDEX IF NOT EXISTS subjects_by_discipline ON subjects(doc->>'$.disciplineId') WHERE doc->>'$.disciplineId' IS NOT NULL;
CREATE INDEX IF NOT EXISTS modules_by_grade ON report_modules(doc->>'$.gradeLevelId',doc->>'$.academicYearId',doc->>'$.order',id);
CREATE INDEX IF NOT EXISTS modules_by_year ON report_modules(doc->>'$.academicYearId');

CREATE INDEX IF NOT EXISTS report_module_order ON report_modules(doc->>'$.order',id);
