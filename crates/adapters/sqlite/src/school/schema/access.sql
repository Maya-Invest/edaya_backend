CREATE TABLE IF NOT EXISTS permission_profiles(
    id TEXT PRIMARY KEY, source TEXT NOT NULL UNIQUE, doc TEXT NOT NULL CHECK(json_valid(doc))
);
CREATE TABLE IF NOT EXISTS permission_bindings(
    id TEXT PRIMARY KEY, staff TEXT NOT NULL REFERENCES staff_members(id) ON DELETE CASCADE,
    year TEXT NOT NULL REFERENCES years(id), profile TEXT NOT NULL REFERENCES permission_profiles(id) ON DELETE CASCADE,
    doc TEXT NOT NULL CHECK(json_valid(doc)), UNIQUE(staff,year,profile)
);
CREATE TABLE IF NOT EXISTS permission_manuals(
    id TEXT PRIMARY KEY, staff TEXT NOT NULL REFERENCES staff_members(id) ON DELETE CASCADE,
    year TEXT NOT NULL REFERENCES years(id), doc TEXT NOT NULL CHECK(json_valid(doc))
);
CREATE INDEX IF NOT EXISTS permission_manual_staff_year ON permission_manuals(staff,year);
CREATE TABLE IF NOT EXISTS permission_defaults(
    id TEXT PRIMARY KEY, staff TEXT NOT NULL REFERENCES staff_members(id) ON DELETE CASCADE,
    year TEXT NOT NULL REFERENCES years(id), doc TEXT NOT NULL CHECK(json_valid(doc)), UNIQUE(staff,year)
);
CREATE TABLE IF NOT EXISTS permission_assignments(
    id TEXT PRIMARY KEY, staff TEXT NOT NULL REFERENCES staff_members(id) ON DELETE CASCADE,
    year TEXT NOT NULL REFERENCES years(id), permission TEXT NOT NULL, status TEXT NOT NULL,
    doc TEXT NOT NULL CHECK(json_valid(doc))
);
CREATE INDEX IF NOT EXISTS permission_staff_year ON permission_assignments(staff,year);
