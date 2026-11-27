-- Retire open student invitations while preserving accepted memberships and message history.
-- A provider may already have received a submission marked as sending.
UPDATE notify.job_recipients r SET status = 'uncertain', failure_reason = 'student_invitations_retired'
FROM notify.jobs j JOIN account_invitations i ON j.delivery_id = i.id AND j.tenant = i.school_id
WHERE r.idempotency_key = j.idempotency_key AND j.job_kind = 'invitation'
  AND i.kind = 'student' AND r.status = 'sending';
--> statement-breakpoint
UPDATE account_invitations
SET status = 'revoked',
    delivery_status = CASE WHEN delivery_status = 'queued' THEN 'skipped' ELSE delivery_status END
WHERE kind = 'student' AND status IN ('pending', 'reissue_required');
--> statement-breakpoint
UPDATE notify.jobs j SET status = 'cancelled', lease_id = NULL, lease_expires_at = NULL,
    failure_reason = 'student_invitations_retired', updated_at = clock_timestamp()
FROM account_invitations i
WHERE j.job_kind = 'invitation' AND j.tenant = i.school_id AND j.delivery_id = i.id
  AND i.kind = 'student' AND j.status IN ('pending', 'failed', 'sending');
--> statement-breakpoint
ALTER TABLE account_invitations ADD CONSTRAINT student_invitations_closed
  CHECK (kind <> 'student' OR status IN ('accepted', 'revoked', 'expired'));
