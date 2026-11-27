UPDATE account_invitations SET status = 'reissue_required', delivery_status = 'skipped'
WHERE status = 'pending' AND token_hash NOT LIKE 'l1:%';
--> statement-breakpoint
UPDATE notify.jobs SET status = 'cancelled', lease_id = NULL, lease_expires_at = NULL,
  failure_reason = 'invitation_reissue_required', updated_at = clock_timestamp()
WHERE job_kind = 'invitation' AND status IN ('pending', 'failed', 'sending')
  AND (metadata IS NULL OR NOT (metadata::jsonb ? 'encryptedToken'));
--> statement-breakpoint
UPDATE school_notification_templates
SET account_invitation = jsonb_set(jsonb_set(jsonb_set(account_invitation,
  '{rich_message,subject}', to_jsonb(regexp_replace(account_invitation #>> '{rich_message,subject}', '\{\{[[:space:]]*invitationCode[[:space:]]*\}\}', '{{inviteUrl}}', 'gi'))),
  '{rich_message,body}', to_jsonb(regexp_replace(account_invitation #>> '{rich_message,body}', '\{\{[[:space:]]*invitationCode[[:space:]]*\}\}', '{{inviteUrl}}', 'gi'))),
  '{simple_message,body}', to_jsonb(regexp_replace(account_invitation #>> '{simple_message,body}', '\{\{[[:space:]]*invitationCode[[:space:]]*\}\}', '{{inviteUrl}}', 'gi')))
WHERE account_invitation::text ~* 'invitationCode';
