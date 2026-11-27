import type { NotifySql } from "./store/types";

export interface SchoolPhoneReceipt {
  id: string;
  attemptId?: string;
  messageId: string;
  destination: string;
  status: "sent" | "delivered" | "read" | "failed";
  timestamp: number;
}
export async function recordSchoolPhoneReceipt(sql: NotifySql, receipt: SchoolPhoneReceipt): Promise<void> {
  await sql.execute(`WITH recorded AS (
    INSERT INTO notify.transport_receipts(receipt_id, attempt_id, message_id, destination, status, occurred_at)
    SELECT $1, attempt_id, $3, $4, $5, to_timestamp($6::double precision/1000)
    FROM notify.delivery_attempts WHERE attempt_id=$2 AND method='whatsapp' AND destination=$4
      AND (provider_message_id IS NULL OR provider_message_id=$3)
    ON CONFLICT DO NOTHING RETURNING *
  ), historical AS (
    UPDATE notify.delivery_attempts a SET transport_status=r.status, provider_message_id=r.message_id, updated_at=clock_timestamp()
    FROM recorded r WHERE a.attempt_id=r.attempt_id AND NOT EXISTS (SELECT 1 FROM notify.job_recipients current WHERE current.attempt_id=a.attempt_id) AND
      (a.transport_status IS NULL OR array_position(ARRAY['sent','failed','delivered','read'],r.status) >
       array_position(ARRAY['sent','failed','delivered','read'],a.transport_status))
    RETURNING a.attempt_id, a.transport_status AS status, a.provider_message_id AS message_id
  ) UPDATE notify.job_recipients AS recipient SET transport_status=recorded.status,
    provider_message_id=recorded.message_id
    FROM recorded WHERE recipient.attempt_id=recorded.attempt_id
    AND (recipient.provider_message_id IS NULL OR recipient.provider_message_id=recorded.message_id)
    AND (recipient.transport_status IS NULL OR
      array_position(ARRAY['sent','failed','delivered','read'],recorded.status) >
      array_position(ARRAY['sent','failed','delivered','read'],recipient.transport_status))`, [receipt.id, receipt.attemptId, receipt.messageId, receipt.destination, receipt.status, receipt.timestamp]);
}
