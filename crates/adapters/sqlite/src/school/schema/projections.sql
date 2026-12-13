CREATE TABLE IF NOT EXISTS reminder_changes(
 event TEXT NOT NULL,resource TEXT NOT NULL,PRIMARY KEY(event,resource)
);
CREATE TABLE IF NOT EXISTS school_changes(
 serial INTEGER PRIMARY KEY AUTOINCREMENT,kind TEXT NOT NULL,resource TEXT NOT NULL,
 payload TEXT CHECK(json_valid(payload)), UNIQUE(kind,resource)
);
CREATE TABLE IF NOT EXISTS school_activity(day TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS school_failures(
 id TEXT PRIMARY KEY, source TEXT NOT NULL UNIQUE CHECK(json_valid(source))
);
CREATE TABLE IF NOT EXISTS object_cleanup(
 key TEXT PRIMARY KEY, after TEXT NOT NULL, retired TEXT
);
CREATE INDEX IF NOT EXISTS object_cleanup_time ON object_cleanup(after,key);
