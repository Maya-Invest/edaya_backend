CREATE TABLE notify.account_notification_locales (
  subject_id text PRIMARY KEY NOT NULL,
  locale text CHECK (locale IN ('fr', 'en')),
  version bigint NOT NULL,
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
