-- School-local family projections. Only ready family documents, open
-- feedback slots and reviewed marks may be added to these sources.
CREATE TABLE IF NOT EXISTS family_papers(
    id TEXT PRIMARY KEY NOT NULL, student TEXT NOT NULL REFERENCES students(id), year TEXT NOT NULL REFERENCES years(id)
);
CREATE TABLE IF NOT EXISTS family_feedback_open(
    id TEXT PRIMARY KEY NOT NULL, student TEXT NOT NULL REFERENCES students(id), class TEXT NOT NULL REFERENCES classes(id)
);
CREATE TABLE IF NOT EXISTS family_portraits(
    id TEXT PRIMARY KEY NOT NULL, student TEXT NOT NULL REFERENCES students(id), status TEXT NOT NULL, created TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS family_marks(
    assessment TEXT NOT NULL, student TEXT NOT NULL REFERENCES students(id), year TEXT NOT NULL REFERENCES years(id),
    PRIMARY KEY(assessment,student)
);
