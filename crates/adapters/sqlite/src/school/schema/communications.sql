-- Personal reads start with a profile or roster, publication starts with an announcement.
CREATE INDEX IF NOT EXISTS targets_by_audience ON announcement_targets(kind,destination);
