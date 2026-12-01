-- Staff delivery history follows the current attempt's strongest receipt.
CREATE FUNCTION notify.invitation_delivery_status(submission text, receipt text) RETURNS text
LANGUAGE sql IMMUTABLE AS $$
  SELECT CASE WHEN receipt='failed' THEN 'failed'
    WHEN receipt IN ('sent','delivered','read') OR submission IN ('sent','read') THEN 'submitted'
    WHEN submission='uncertain' THEN 'uncertain'
    WHEN submission='cancelled' THEN 'skipped'
    WHEN submission IN ('failed','rejected') THEN 'failed'
    ELSE NULL END;
$$;
--> statement-breakpoint
CREATE OR REPLACE FUNCTION notify.update_invitation_delivery() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE projected text := notify.invitation_delivery_status(NEW.status, NEW.transport_status);
BEGIN
  IF projected IS NOT NULL THEN
    UPDATE account_invitations i SET delivery_status=projected
    FROM notify.jobs j WHERE j.idempotency_key=NEW.idempotency_key AND j.job_kind='invitation'
      AND j.delivery_id=i.id AND j.tenant=i.school_id AND i.delivery_status IS DISTINCT FROM projected;
  END IF;
  RETURN NEW;
END;
$$;
--> statement-breakpoint
DROP TRIGGER update_invitation_delivery ON notify.job_recipients;
--> statement-breakpoint
CREATE TRIGGER update_invitation_delivery AFTER INSERT OR UPDATE OF status,transport_status ON notify.job_recipients
FOR EACH ROW WHEN (NEW.channel IN ('email','sms')) EXECUTE FUNCTION notify.update_invitation_delivery();
--> statement-breakpoint
UPDATE account_invitations i SET delivery_status=notify.invitation_delivery_status(r.status,r.transport_status)
FROM notify.jobs j JOIN notify.job_recipients r USING (idempotency_key)
WHERE j.job_kind='invitation' AND i.school_id=j.tenant AND i.id=j.delivery_id
  AND r.channel IN ('email','sms') AND r.transport_status IN ('sent','failed','delivered','read');
