CREATE TABLE IF NOT EXISTS academic_periods(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    year TEXT GENERATED ALWAYS AS (json_extract(doc,'$.academicYearId')) STORED NOT NULL REFERENCES years(id)
);

CREATE TABLE IF NOT EXISTS period_definitions(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
    year TEXT GENERATED ALWAYS AS (json_extract(doc,'$.academicYearId')) STORED NOT NULL REFERENCES years(id)
);

CREATE TABLE IF NOT EXISTS grade_levels(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE
);
