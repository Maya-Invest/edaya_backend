CREATE TABLE IF NOT EXISTS identity_rows(
 kind TEXT NOT NULL, key TEXT NOT NULL, doc TEXT NOT NULL CHECK(json_valid(doc)), expires INTEGER NOT NULL,
 PRIMARY KEY(kind,key)
);
CREATE INDEX IF NOT EXISTS identity_ttl ON identity_rows(expires) WHERE expires>0;
CREATE INDEX IF NOT EXISTS identity_sessions ON identity_rows(json_extract(doc,'$.accountId'),expires) WHERE kind='session';
