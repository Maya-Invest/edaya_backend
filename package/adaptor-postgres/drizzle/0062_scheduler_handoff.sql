-- Mark only transactions that actually create or advance a scheduling signal.
-- The local setting follows savepoints and is cleared at the transaction boundary.
CREATE FUNCTION mark_scheduler_work() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  PERFORM set_config('edaya.scheduler_changed', 'yes', true);
  RETURN NULL;
END $$;
--> statement-breakpoint
CREATE TRIGGER scheduler_work_created AFTER INSERT ON scheduler_signals
FOR EACH ROW WHEN (current_setting('edaya.scheduler_changed', true) IS DISTINCT FROM 'yes')
EXECUTE FUNCTION mark_scheduler_work();
--> statement-breakpoint
CREATE TRIGGER scheduler_work_advanced AFTER UPDATE OF revision ON scheduler_signals
FOR EACH ROW WHEN (OLD.revision <> NEW.revision AND current_setting('edaya.scheduler_changed', true) IS DISTINCT FROM 'yes')
EXECUTE FUNCTION mark_scheduler_work();
--> statement-breakpoint
-- A rebuilt scheduler must also resume outstanding school delivery updates.
CREATE OR REPLACE FUNCTION rebuild_scheduler_signals() RETURNS void LANGUAGE sql AS $$
 INSERT INTO scheduler_signals(kind,source_id)
 SELECT kind,source_id FROM scheduler_signals WHERE kind NOT IN ('outbox','notification') OR published<revision
 UNION SELECT job_key,s.id FROM cron_job_schedules CROSS JOIN schools s
 UNION SELECT 'outbox',id FROM command_outbox WHERE status IN ('pending','failed','running','dead')
 UNION SELECT 'notification',idempotency_key FROM notify.jobs WHERE job_kind IN ('school','invitation') AND (delivery_events_due_at IS NOT NULL OR status IN ('pending','failed','sending','dead'))
 ORDER BY 1,2 ON CONFLICT(kind,source_id) DO UPDATE SET revision=scheduler_signals.revision+1
$$;
