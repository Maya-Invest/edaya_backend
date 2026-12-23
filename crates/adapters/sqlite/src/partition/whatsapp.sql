CREATE TABLE IF NOT EXISTS whatsapp_attempts (
    reference TEXT PRIMARY KEY,
    created INTEGER NOT NULL,
    doc TEXT NOT NULL,
    message TEXT GENERATED ALWAYS AS (doc->>'$.id') UNIQUE
);
CREATE INDEX IF NOT EXISTS whatsapp_created ON whatsapp_attempts(created);
CREATE TABLE IF NOT EXISTS whatsapp_reviews (
    account TEXT NOT NULL,
    name TEXT NOT NULL,
    language TEXT NOT NULL,
    status TEXT NOT NULL,
    updated INTEGER NOT NULL,
    PRIMARY KEY(account,name,language)
);
CREATE INDEX IF NOT EXISTS whatsapp_pending ON whatsapp_attempts(doc->>'$.recipient',created)
    WHERE message IS NULL;
CREATE UNIQUE INDEX IF NOT EXISTS whatsapp_provisional ON whatsapp_attempts(doc->>'$.provisional.id')
    WHERE message IS NULL;
