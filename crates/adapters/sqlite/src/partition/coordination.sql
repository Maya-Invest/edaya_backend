CREATE TABLE IF NOT EXISTS object_owner(
 slot INTEGER PRIMARY KEY CHECK(slot=1), name TEXT NOT NULL UNIQUE, version INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS object_decisions(
 operation TEXT PRIMARY KEY, digest TEXT NOT NULL, outcome TEXT NOT NULL CHECK(outcome IN ('pending','commit','abort')),
 result TEXT NOT NULL CHECK(json_valid(result))
);
CREATE TABLE IF NOT EXISTS object_barriers(
 scope TEXT PRIMARY KEY, epoch INTEGER NOT NULL, operation TEXT NOT NULL, blocked INTEGER NOT NULL CHECK(blocked IN (0,1))
);
CREATE TABLE IF NOT EXISTS object_heads(
 destination TEXT NOT NULL, stream TEXT NOT NULL, generation INTEGER NOT NULL, serial INTEGER NOT NULL,
 PRIMARY KEY(destination,stream)
);
CREATE TABLE IF NOT EXISTS object_outbox(
 event TEXT PRIMARY KEY, destination TEXT NOT NULL, stream TEXT NOT NULL, generation INTEGER NOT NULL,
 serial INTEGER NOT NULL, correlation TEXT NOT NULL, payload TEXT NOT NULL CHECK(json_valid(payload)),
 due INTEGER, attempt INTEGER NOT NULL DEFAULT 0, claim TEXT, delivered INTEGER,
 UNIQUE(destination,stream,generation,serial)
);
CREATE INDEX IF NOT EXISTS object_due ON object_outbox(due,event) WHERE due IS NOT NULL;
CREATE INDEX IF NOT EXISTS object_due_order ON object_outbox(due,generation,serial,event) WHERE due IS NOT NULL;
CREATE INDEX IF NOT EXISTS object_pending_order ON object_outbox(destination,stream,generation,serial,event) WHERE delivered IS NULL;
CREATE TABLE IF NOT EXISTS object_inbox(
 source TEXT NOT NULL, stream TEXT NOT NULL, generation INTEGER NOT NULL, serial INTEGER NOT NULL,
 required INTEGER NOT NULL, PRIMARY KEY(source,stream)
);
CREATE TABLE IF NOT EXISTS object_receipts(
 source TEXT NOT NULL, event TEXT NOT NULL, digest TEXT NOT NULL, PRIMARY KEY(source,event)
);
CREATE TABLE IF NOT EXISTS object_views(
 source TEXT NOT NULL, stream TEXT NOT NULL, resource TEXT NOT NULL, payload TEXT NOT NULL CHECK(json_valid(payload)),
 PRIMARY KEY(source,stream,resource)
);
CREATE TABLE IF NOT EXISTS object_deadlines(
 task TEXT PRIMARY KEY, due INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS deadlines_by_due ON object_deadlines(due);

CREATE TABLE IF NOT EXISTS object_prepared(
 singleton INTEGER PRIMARY KEY CHECK(singleton=1), operation TEXT NOT NULL UNIQUE, record TEXT NOT NULL CHECK(json_valid(record))
);
CREATE INDEX IF NOT EXISTS object_pending_ack ON object_outbox(correlation) WHERE delivered IS NULL;
CREATE INDEX IF NOT EXISTS object_pending_stream ON object_outbox(stream) WHERE delivered IS NULL;
CREATE TABLE IF NOT EXISTS object_subscriptions(
 token INTEGER PRIMARY KEY AUTOINCREMENT, target TEXT NOT NULL, scope TEXT NOT NULL,
 resource TEXT NOT NULL, until_ms INTEGER NOT NULL, dirty INTEGER NOT NULL DEFAULT 0,
 UNIQUE(target,scope)
);
CREATE INDEX IF NOT EXISTS subscriptions_by_resource ON object_subscriptions(scope,resource);
CREATE INDEX IF NOT EXISTS changed_subscriptions ON object_subscriptions(dirty,token) WHERE dirty=1;
CREATE TABLE IF NOT EXISTS object_leases(
 source TEXT NOT NULL, scope TEXT NOT NULL, token INTEGER NOT NULL, until_ms INTEGER NOT NULL,
 payload TEXT CHECK(payload IS NULL OR json_valid(payload)), PRIMARY KEY(source,scope)
);
CREATE TABLE IF NOT EXISTS object_recording (enabled INTEGER PRIMARY KEY CHECK(enabled=1));
CREATE TABLE IF NOT EXISTS object_changes (serial INTEGER PRIMARY KEY, entry TEXT NOT NULL CHECK(json_valid(entry)));

CREATE TABLE IF NOT EXISTS object_applying(source TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS object_jobs(kind TEXT PRIMARY KEY, token INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS object_versions(resource TEXT PRIMARY KEY, revision INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS object_disposals(key TEXT PRIMARY KEY);
