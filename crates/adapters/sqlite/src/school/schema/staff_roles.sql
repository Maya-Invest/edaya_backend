CREATE TABLE IF NOT EXISTS staff_roles(
 doc TEXT NOT NULL CHECK(json_valid(doc)),id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS teacher_annual_profiles(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
 teacher TEXT GENERATED ALWAYS AS (doc->>'$.teacherId') STORED NOT NULL REFERENCES teachers(id),
 year TEXT GENERATED ALWAYS AS (doc->>'$.academicYearId') STORED NOT NULL REFERENCES years(id),
 UNIQUE(teacher,year)
);
