CREATE TABLE identity.notification_language (
  account_id text PRIMARY KEY REFERENCES identity.account(id) ON DELETE CASCADE,
  locale text CHECK (locale IN ('fr','en')),
  version bigint NOT NULL,
  synced_version bigint NOT NULL DEFAULT 0,
  updated_at bigint NOT NULL
);
--> statement-breakpoint
CREATE INDEX notification_language_unsynced_idx ON identity.notification_language (updated_at) WHERE synced_version < version;
