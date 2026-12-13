CREATE TABLE IF NOT EXISTS command_receipts(
    scope TEXT PRIMARY KEY NOT NULL, digest TEXT NOT NULL, result TEXT NOT NULL CHECK(json_valid(result))
);
CREATE TABLE IF NOT EXISTS command_audit(
    scope TEXT PRIMARY KEY NOT NULL REFERENCES command_receipts(scope),
    action TEXT NOT NULL, actor TEXT NOT NULL, resource TEXT NOT NULL, recorded_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS command_outbox(
    scope TEXT NOT NULL REFERENCES command_receipts(scope),
    event TEXT NOT NULL, resource TEXT NOT NULL, processed_at TEXT,
    PRIMARY KEY(scope,event)
);

CREATE INDEX IF NOT EXISTS bulletin_replacement_outbox ON command_outbox(resource)
    WHERE event='bulletin.replacement';
