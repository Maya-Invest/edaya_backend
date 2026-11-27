-- A job commits its delivery results and pending school updates in the same statement.
ALTER TABLE notify.jobs
  ADD COLUMN delivery_events jsonb NOT NULL DEFAULT '[]'::jsonb,
  ADD COLUMN delivery_events_due_at timestamptz;
--> statement-breakpoint
CREATE INDEX notify_jobs_delivery_events_due ON notify.jobs(delivery_events_due_at)
  WHERE delivery_events_due_at IS NOT NULL;
