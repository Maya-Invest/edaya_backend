CREATE INDEX IF NOT EXISTS delivery_attempts_job_idx ON notify.delivery_attempts (job_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS transport_receipts_attempt_idx ON notify.transport_receipts (attempt_id);
--> statement-breakpoint
CREATE TABLE notification_inspection_read_audit (
  id text PRIMARY KEY NOT NULL,
  school_id text,
  delivery_id text,
  operation text NOT NULL CHECK (operation IN ('list', 'detail')),
  actor_id text NOT NULL,
  actor_kind text NOT NULL,
  subject_id text NOT NULL,
  filters jsonb,
  result_count integer NOT NULL,
  read_at timestamp NOT NULL
);
--> statement-breakpoint
CREATE INDEX notification_inspection_read_audit_school_idx ON notification_inspection_read_audit USING btree (school_id, read_at);
--> statement-breakpoint
CREATE INDEX notification_inspection_read_audit_delivery_idx ON notification_inspection_read_audit USING btree (delivery_id);
