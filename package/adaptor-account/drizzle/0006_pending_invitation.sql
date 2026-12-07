ALTER TABLE identity.account DROP CONSTRAINT account_status_check,
  ADD CONSTRAINT account_status_check CHECK (status IN ('active','disabled','pending_invitation'));
--> statement-breakpoint
-- Verification was previously recorded during preparation, even for abandoned claims.
-- Keep accounts that ever completed sign-in, including those whose sessions expired.
UPDATE identity.account a SET status='pending_invitation'
WHERE a.status='active'
  AND EXISTS (SELECT 1 FROM identity.security_event e WHERE e.account_id=a.id AND e.event='invitation_contact_verified')
  AND NOT EXISTS (SELECT 1 FROM identity.security_event e WHERE e.account_id=a.id AND e.event='authentication_completed')
  AND NOT EXISTS (SELECT 1 FROM identity.session s WHERE s.account_id=a.id);
--> statement-breakpoint
-- Move a verified legacy enrollment back to its redemption until activation.
UPDATE identity.invitation_redemption r
SET data=jsonb_set(r.data,'{enrollmentStep}',s.data->'lastStep')
FROM identity.security s JOIN identity.account a ON a.id=s.account_id
WHERE a.status='pending_invitation' AND r.data->>'accountId'=a.id
  AND r.data->>'enrollmentSecret'=s.data->>'secret' AND s.data->'lastStep' IS NOT NULL;
--> statement-breakpoint
DELETE FROM identity.security s USING identity.account a
WHERE s.account_id=a.id AND a.status='pending_invitation';
