ALTER TABLE account_invitations ADD COLUMN phone_method text CHECK (phone_method IN ('sms', 'whatsapp'));
--> statement-breakpoint
ALTER TABLE school_notification_templates ADD COLUMN phone_policy jsonb;
--> statement-breakpoint
ALTER TABLE notify.job_recipients ADD COLUMN attempt_id text, ADD COLUMN method text, ADD COLUMN destination text, ADD COLUMN transport_status text;
--> statement-breakpoint
CREATE UNIQUE INDEX notify_recipient_attempt ON notify.job_recipients (attempt_id) WHERE attempt_id IS NOT NULL;
--> statement-breakpoint
CREATE TABLE notify.transport_receipts (
  receipt_id text PRIMARY KEY, attempt_id text NOT NULL, message_id text NOT NULL, destination text NOT NULL,
  status text NOT NULL, occurred_at timestamptz NOT NULL
);
--> statement-breakpoint
CREATE TABLE notify.delivery_attempts (
  attempt_id text PRIMARY KEY, job_id text NOT NULL REFERENCES notify.jobs(idempotency_key) ON DELETE CASCADE,
  purpose text NOT NULL, subject_id text NOT NULL, channel text NOT NULL, method text NOT NULL, destination text NOT NULL,
  status text NOT NULL, provider_message_id text, reason text, transport_status text,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(), updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
--> statement-breakpoint
CREATE FUNCTION notify.track_delivery_attempt() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO notify.delivery_attempts(attempt_id,job_id,purpose,subject_id,channel,method,destination,status,provider_message_id,reason,transport_status)
  SELECT NEW.attempt_id,NEW.idempotency_key,CASE WHEN job_kind='school' THEN 'business' ELSE job_kind END,
    NEW.subject_id,NEW.channel,NEW.method,NEW.destination,NEW.status,NEW.provider_message_id,NEW.failure_reason,NEW.transport_status
  FROM notify.jobs WHERE idempotency_key=NEW.idempotency_key
  ON CONFLICT(attempt_id) DO UPDATE SET status=EXCLUDED.status,reason=EXCLUDED.reason,
    provider_message_id=coalesce(notify.delivery_attempts.provider_message_id,EXCLUDED.provider_message_id),
    transport_status=coalesce(EXCLUDED.transport_status,notify.delivery_attempts.transport_status),updated_at=clock_timestamp();
  RETURN NEW;
END;
$$;
--> statement-breakpoint
CREATE TRIGGER track_delivery_attempt AFTER INSERT OR UPDATE ON notify.job_recipients
FOR EACH ROW WHEN (NEW.attempt_id IS NOT NULL) EXECUTE FUNCTION notify.track_delivery_attempt();
--> statement-breakpoint
CREATE TABLE notify.profile_preferences (
  school_id text NOT NULL, kind text NOT NULL CHECK(kind IN ('teacher','guardian')), profile_id text NOT NULL, subject_id text NOT NULL,
  preferences jsonb NOT NULL, PRIMARY KEY(school_id,kind,profile_id,subject_id)
);
--> statement-breakpoint
INSERT INTO notify.profile_preferences
SELECT school_id,'guardian',id,coalesce(subject_id,''),jsonb_build_object('emailSource',CASE WHEN email IS NULL THEN 'use_sign_in' ELSE 'custom' END,
  'phoneSource',CASE WHEN phone IS NULL THEN 'use_sign_in' ELSE 'custom' END,'customEmail',email,'customPhone',phone,
  'emailEnabled',email_notifications_enabled,'phoneEnabled',sms_notifications_enabled,
  'pushEnabled',push_notifications_enabled,'phoneMethod',CASE WHEN sms_notifications_enabled THEN 'sms' ELSE 'school_default' END)
FROM guardians;
--> statement-breakpoint
INSERT INTO notify.profile_preferences
SELECT school_id,'teacher',id,coalesce(subject_id,''),jsonb_build_object('emailSource',CASE WHEN notification_email IS NULL THEN 'use_sign_in' ELSE 'custom' END,
  'phoneSource',CASE WHEN notification_phone IS NULL THEN 'use_sign_in' ELSE 'custom' END,
  'customEmail',notification_email,'customPhone',notification_phone,'emailEnabled',coalesce(notification_email,email) IS NOT NULL,
  'phoneEnabled',notification_phone IS NOT NULL,'pushEnabled',false,'phoneMethod',CASE WHEN notification_phone IS NULL THEN 'school_default' ELSE 'sms' END)
FROM teachers;
--> statement-breakpoint
-- An unlinked legacy profile can retain its opt-outs until the first verified account link.
CREATE FUNCTION notify.claim_legacy_profile_preferences() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NULLIF(OLD.subject_id,'') IS NULL AND NULLIF(NEW.subject_id,'') IS NOT NULL THEN
    WITH legacy AS (
      DELETE FROM notify.profile_preferences WHERE school_id=NEW.school_id AND kind=TG_ARGV[0]
        AND profile_id=NEW.id AND subject_id='' RETURNING preferences
    ) INSERT INTO notify.profile_preferences (school_id,kind,profile_id,subject_id,preferences)
      SELECT NEW.school_id,TG_ARGV[0],NEW.id,NEW.subject_id,preferences FROM legacy
      ON CONFLICT (school_id,kind,profile_id,subject_id) DO NOTHING;
  END IF;
  RETURN NEW;
END;
$$;
--> statement-breakpoint
CREATE TRIGGER guardian_claim_messaging_preferences AFTER UPDATE OF subject_id ON guardians
  FOR EACH ROW EXECUTE FUNCTION notify.claim_legacy_profile_preferences('guardian');
--> statement-breakpoint
CREATE TRIGGER teacher_claim_messaging_preferences AFTER UPDATE OF subject_id ON teachers
  FOR EACH ROW EXECUTE FUNCTION notify.claim_legacy_profile_preferences('teacher');
--> statement-breakpoint
CREATE TABLE notify.contact_challenges (
  id uuid PRIMARY KEY, school_id text NOT NULL, profile_kind text NOT NULL, profile_id text NOT NULL, subject_id text NOT NULL,
  kind text NOT NULL CHECK(kind IN ('email','phone')), value text NOT NULL, digest text NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(), expires_at timestamptz NOT NULL DEFAULT now()+interval '5 minutes',
  attempts int NOT NULL DEFAULT 0, consumed boolean NOT NULL DEFAULT false
);
--> statement-breakpoint
CREATE INDEX contact_challenge_account ON notify.contact_challenges(subject_id,created_at);
--> statement-breakpoint
CREATE INDEX contact_challenge_destination ON notify.contact_challenges(kind,value,created_at);
