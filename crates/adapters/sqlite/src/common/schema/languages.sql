CREATE TABLE IF NOT EXISTS account_languages(
    subject TEXT PRIMARY KEY,
    locale TEXT CHECK(locale IN ('en','fr')),
    revision INTEGER NOT NULL CHECK(revision > 0)
);
CREATE INDEX IF NOT EXISTS account_language_value ON account_languages(locale);
