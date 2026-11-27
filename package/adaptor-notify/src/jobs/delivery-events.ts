import type { NormalizedDeliveryEvent } from "@edaya/core";
import type { NotifyRuntime } from "../runtime";

interface StoredBatch {
  id: string;
  events: Array<Omit<NormalizedDeliveryEvent, "occurredAt"> & { occurredAt: string }>;
}

/** Replay one committed batch in order. School delivery transitions are idempotent. */
export async function reportPendingDeliveryEvents(jobId: string, deps: Pick<NotifyRuntime, "sql" | "onDeliveryEvent" | "log">): Promise<void> {
  if (!deps.onDeliveryEvent)
    return;
  const [claimed] = await deps.sql.query<{ batch: StoredBatch }>(`
    UPDATE notify.jobs SET delivery_events_due_at = clock_timestamp() + INTERVAL '1 minute'
    WHERE idempotency_key = $1 AND delivery_events_due_at <= clock_timestamp()
    RETURNING delivery_events->0 AS batch`, [jobId]);
  if (!claimed)
    return;
  try {
    for (const event of claimed.batch.events)
      await deps.onDeliveryEvent({ ...event, occurredAt: new Date(event.occurredAt) });
  }
  catch {
    deps.log("notify delivery event failed", { idempotencyKey: jobId, code: "NOTIFY_DELIVERY_EVENT_FAILED" });
    return;
  }
  // A late acknowledgement can only remove the batch it actually applied.
  await deps.sql.execute(`UPDATE notify.jobs SET delivery_events = delivery_events - 0,
    delivery_events_due_at = CASE WHEN jsonb_array_length(delivery_events) > 1 THEN clock_timestamp() END
    WHERE idempotency_key = $1 AND delivery_events->0->>'id' = $2`, [jobId, claimed.batch.id]);
}
