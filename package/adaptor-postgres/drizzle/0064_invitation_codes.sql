ALTER TABLE account_invitations ADD COLUMN delivery_status text NOT NULL DEFAULT 'queued';
--> statement-breakpoint
UPDATE account_invitations SET status = 'reissue_required', delivery_status='skipped'
WHERE status = 'pending' AND token_hash NOT LIKE 'c1:%';
--> statement-breakpoint
UPDATE notify.jobs SET status = 'cancelled', lease_id = NULL, lease_expires_at = NULL,
  failure_reason = 'invitation_reissue_required', updated_at = clock_timestamp()
WHERE job_kind = 'invitation' AND status IN ('pending','failed','sending');
--> statement-breakpoint
UPDATE notify.jobs SET metadata = (metadata::jsonb - 'inviteUrl')::text,
  body = '', title = 'Invitation', email_body = NULL, sms_body = NULL, email_subject = NULL
WHERE job_kind = 'invitation' AND metadata::jsonb ? 'inviteUrl';
--> statement-breakpoint
-- Discard link instructions while retaining unrelated school-authored paragraphs.
CREATE FUNCTION pg_temp.invitation_code_copy(value text, fallback text) RETURNS text LANGUAGE sql AS $$
  SELECT coalesce(nullif(trim(regexp_replace(regexp_replace(regexp_replace(
    value, '<a([[:space:]][^>]*)?>[^<]*</a>', '', 'gi'),
    'https?://[^[:space:]<>"]+|\{\{[[:space:]]*inviteUrl[[:space:]]*\}\}', '{{invitationCode}}', 'gi'),
    '<p>[[:space:]]*(This link|Ce lien)[^<]*</p>|<p>[[:space:]]*</p>', '', 'gi')), ''), fallback);
$$;
--> statement-breakpoint
UPDATE school_notification_templates SET account_invitation =
  jsonb_set(jsonb_set(jsonb_set(account_invitation,
    '{rich_message,subject}', to_jsonb(pg_temp.invitation_code_copy(account_invitation #>> '{rich_message,subject}', '{{schoolName}}'))),
    '{rich_message,body}', to_jsonb(pg_temp.invitation_code_copy(account_invitation #>> '{rich_message,body}', '{{schoolName}}'))),
    '{simple_message,body}', to_jsonb(pg_temp.invitation_code_copy(account_invitation #>> '{simple_message,body}', '{{schoolName}}')))
WHERE account_invitation::text ~* 'inviteUrl|<a[[:space:]]|https?://';
--> statement-breakpoint
UPDATE account_invitations i SET delivery_status = coalesce((
  SELECT CASE WHEN r.status IN ('sent','read') THEN 'submitted'
    WHEN r.status IN ('failed','rejected') THEN 'failed'
    WHEN r.status='cancelled' THEN 'skipped' ELSE 'uncertain' END
  FROM notify.job_recipients r JOIN notify.jobs j USING (idempotency_key)
  WHERE j.tenant=i.school_id AND j.delivery_id=i.id AND j.job_kind='invitation'
    AND r.channel IN ('email','sms') LIMIT 1
), 'uncertain') WHERE i.status <> 'reissue_required' AND i.token_hash NOT LIKE 'c1:%';
--> statement-breakpoint
CREATE FUNCTION notify.update_invitation_delivery() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  UPDATE account_invitations i SET delivery_status = CASE
    WHEN NEW.status = 'sent' THEN 'submitted'
    WHEN NEW.status = 'uncertain' THEN 'uncertain'
    WHEN NEW.status = 'cancelled' THEN 'skipped'
    ELSE 'failed' END
  FROM notify.jobs j WHERE j.idempotency_key = NEW.idempotency_key
    AND j.job_kind='invitation' AND j.delivery_id = i.id AND j.tenant = i.school_id;
  RETURN NEW;
END;
$$;
--> statement-breakpoint
CREATE TRIGGER update_invitation_delivery AFTER INSERT OR UPDATE OF status ON notify.job_recipients
FOR EACH ROW WHEN (NEW.channel IN ('email','sms') AND NEW.status IN ('sent','uncertain','cancelled','rejected','failed'))
EXECUTE FUNCTION notify.update_invitation_delivery();

--> statement-breakpoint
CREATE FUNCTION notify.cancel_invitation_delivery() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  UPDATE account_invitations i SET delivery_status = CASE WHEN EXISTS (
    SELECT 1 FROM notify.job_recipients r WHERE r.idempotency_key = NEW.idempotency_key
      AND r.status IN ('sending','uncertain') AND r.channel IN ('email','sms')
  ) THEN 'uncertain' ELSE 'skipped' END
  WHERE i.id = NEW.delivery_id AND i.school_id = NEW.tenant AND i.delivery_status = 'queued';
  RETURN NEW;
END;
$$;
--> statement-breakpoint
CREATE TRIGGER cancel_invitation_delivery AFTER UPDATE OF status ON notify.jobs
FOR EACH ROW WHEN (NEW.job_kind = 'invitation' AND NEW.status = 'cancelled')
EXECUTE FUNCTION notify.cancel_invitation_delivery();
