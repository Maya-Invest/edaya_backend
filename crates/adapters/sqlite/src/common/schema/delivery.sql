CREATE TABLE IF NOT EXISTS message_deliveries(
 doc TEXT NOT NULL CHECK(json_valid(doc)),trail TEXT CHECK(trail IS NULL OR json_valid(trail)),
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
 school TEXT GENERATED ALWAYS AS (doc->>'$.schoolId') STORED NOT NULL,
 subject TEXT GENERATED ALWAYS AS (doc->>'$.subjectId') STORED NOT NULL,
 kind TEXT GENERATED ALWAYS AS (doc->>'$.recipientKind') STORED,
 recipient TEXT GENERATED ALWAYS AS (doc->>'$.recipientId') STORED,
 created TEXT GENERATED ALWAYS AS (doc->>'$.createdAt') STORED NOT NULL,
 sent TEXT GENERATED ALWAYS AS (coalesce(doc->>'$.sentAt',doc->>'$.createdAt')) STORED NOT NULL
);
CREATE INDEX IF NOT EXISTS deliveries_by_recipient ON message_deliveries(school,subject,kind,recipient,sent DESC,id DESC);
CREATE INDEX IF NOT EXISTS deliveries_in_school ON message_deliveries(school,created DESC,id DESC);
CREATE INDEX IF NOT EXISTS delivery_log ON message_deliveries(created DESC,id DESC);
CREATE TABLE IF NOT EXISTS notification_settings(
 slot INTEGER PRIMARY KEY CHECK(slot=1),doc TEXT NOT NULL CHECK(json_valid(doc))
);
CREATE TABLE IF NOT EXISTS announcements(
 doc TEXT NOT NULL CHECK(json_valid(doc)), id TEXT GENERATED ALWAYS AS(doc->>'$.id') STORED UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS announcement_targets(
 doc TEXT NOT NULL CHECK(json_valid(doc)), id TEXT GENERATED ALWAYS AS(doc->>'$.id') STORED UNIQUE NOT NULL,
 announcement TEXT GENERATED ALWAYS AS(doc->>'$.announcementId') STORED NOT NULL REFERENCES announcements(id),
 kind TEXT GENERATED ALWAYS AS(doc->>'$.targetKind') STORED NOT NULL,
 destination TEXT GENERATED ALWAYS AS(doc->>'$.targetId') STORED
);
CREATE INDEX IF NOT EXISTS audience_by_announcement ON announcement_targets(announcement,kind,destination);
CREATE TABLE IF NOT EXISTS notification_outbox(
 delivery TEXT PRIMARY KEY REFERENCES message_deliveries(id),
 status TEXT NOT NULL DEFAULT 'pending', attempts INTEGER NOT NULL DEFAULT 0,
 next_attempt TEXT, last_failure TEXT, scope TEXT CHECK(json_valid(scope))
);
CREATE INDEX IF NOT EXISTS queued_notifications ON notification_outbox(status,next_attempt);

-- A publication lease suppresses repeated queue sends. It never marks a provider attempt.
CREATE TABLE IF NOT EXISTS dispatch_leases(
 kind TEXT NOT NULL, id TEXT NOT NULL, version INTEGER NOT NULL, expires INTEGER,
 ticket TEXT NOT NULL UNIQUE DEFAULT (lower(hex(randomblob(16)))),
 PRIMARY KEY(kind,id)
);
CREATE INDEX IF NOT EXISTS dispatch_expiry ON dispatch_leases(expires);

CREATE INDEX IF NOT EXISTS deliveries_by_source ON message_deliveries(doc->>'$.sourceKey',created DESC,id DESC)
    WHERE doc->>'$.sourceKey' IS NOT NULL;
CREATE INDEX IF NOT EXISTS deliveries_by_event ON message_deliveries(doc->>'$.eventKey',created DESC,id DESC)
    WHERE doc->>'$.eventKey' IS NOT NULL;
CREATE INDEX IF NOT EXISTS deliveries_by_recipient_id ON message_deliveries(recipient,created DESC,id DESC)
    WHERE recipient IS NOT NULL;
CREATE INDEX IF NOT EXISTS deliveries_by_kind ON message_deliveries(kind,created DESC,id DESC)
    WHERE kind IS NOT NULL;
CREATE INDEX IF NOT EXISTS deliveries_by_instant ON message_deliveries(julianday(created));
CREATE INDEX IF NOT EXISTS deliveries_by_announcement ON message_deliveries(doc->>'$.announcementId')
 WHERE doc->>'$.announcementId' IS NOT NULL;
