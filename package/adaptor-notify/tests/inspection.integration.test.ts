import { readFileSync } from "node:fs";
import { expect, test } from "bun:test";
import { buildNotifyJobId } from "../src/ids";
import { readDeliveryTrails, recordInspectionRead } from "../src/inspection";
import { recordSchoolPhoneReceipt } from "../src/whatsapp-receipts";
import { createTestNotifyRuntime } from "./harness";

const migration = readFileSync(new URL("../../adaptor-postgres/drizzle/0074_notification_inspection.sql", import.meta.url), "utf8");

test("trails are read per channel and per attempt, joined to receipts, and stay inside the tenant", async () => {
  const fixture = await createTestNotifyRuntime();
  try {
    const { sql } = fixture.runtime;
    for (const statement of migration.split("--> statement-breakpoint"))
      await sql.execute(statement);
    for (const tenant of ["school-a", "school-b"]) {
      await sql.execute(`INSERT INTO notify.jobs (idempotency_key, tenant, job_kind, event_key, title, body, metadata, delivery_id, status)
        VALUES ($1, $2, 'school', 'incident.recorded', 'Title', 'Body', $3, 'delivery', 'sent')`, [buildNotifyJobId("school", tenant, "delivery"), tenant, JSON.stringify({ locale: "en" })]);
    }
    const key = buildNotifyJobId("school", "school-a", "delivery");
    const recipient = `INSERT INTO notify.job_recipients (idempotency_key, subject_id, channel, status, attempt_id, method, destination, failure_reason)
      VALUES ($1, 'login', $2, $3, $4, $5, $6, $7)
      ON CONFLICT (idempotency_key, subject_id, channel) DO UPDATE SET status = EXCLUDED.status, attempt_id = EXCLUDED.attempt_id, failure_reason = EXCLUDED.failure_reason`;
    await sql.execute(recipient, [key, "queued", "pending", null, null, null, null]);
    // First WhatsApp attempt is uncertain; the retry is accepted and receives receipts.
    await sql.execute(recipient, [key, "sms", "uncertain", "attempt-1", "whatsapp", "+2250700000001", "WHATSAPP_DELIVERY_UNCERTAIN"]);
    await sql.execute(recipient, [key, "sms", "sent", "attempt-2", "whatsapp", "+2250700000001", null]);
    await sql.execute(recipient, [key, "email", "sent", "attempt-3", "email", "a@example.test", null]);
    await recordSchoolPhoneReceipt(sql, { id: "receipt-1", attemptId: "attempt-2", messageId: "wamid", destination: "+2250700000001", status: "delivered", timestamp: 1_000 });

    const [trail, ...rest] = await readDeliveryTrails(sql, [{ schoolId: "school-a", deliveryId: "delivery" }]);
    expect(rest).toHaveLength(0);
    expect(trail).toMatchObject({ schoolId: "school-a", deliveryId: "delivery", locale: "en", jobStatus: "sent" });
    expect(trail!.channels.map(channel => channel.channel)).toEqual(["email", "sms"]);
    const phone = trail!.channels.find(channel => channel.channel === "sms")!;
    expect(phone).toMatchObject({ status: "sent", method: "whatsapp", currentAttemptId: "attempt-2", transportStatus: "delivered", providerMessageId: "wamid" });
    expect(phone.attempts.map(attempt => [attempt.attemptId, attempt.status, attempt.receipts.map(receipt => receipt.status)])).toEqual([
      ["attempt-1", "uncertain", []],
      ["attempt-2", "sent", ["delivered"]],
    ]);

    expect((await readDeliveryTrails(sql, [{ schoolId: "school-b", deliveryId: "delivery" }]))[0]!.channels).toEqual([]);
    expect(await readDeliveryTrails(sql, [{ schoolId: "school-c", deliveryId: "delivery" }])).toEqual([]);

    await recordInspectionRead(sql, { id: "audit-1", schoolId: "school-a", deliveryId: "delivery", operation: "detail", actorId: "operator", actorKind: "platform", subjectId: "subject", resultCount: 1, readAt: new Date("2026-11-28T00:00:00Z") });
    expect(await sql.query("SELECT id, school_id, delivery_id, operation, actor_kind FROM notification_inspection_read_audit")).toEqual([
      { id: "audit-1", school_id: "school-a", delivery_id: "delivery", operation: "detail", actor_kind: "platform" },
    ]);
    const indexes = await sql.query<{ indexname: string }>("SELECT indexname FROM pg_indexes WHERE schemaname = 'notify' AND indexname IN ('delivery_attempts_job_idx', 'transport_receipts_attempt_idx') ORDER BY indexname");
    expect(indexes.map(row => row.indexname)).toEqual(["delivery_attempts_job_idx", "transport_receipts_attempt_idx"]);
  }
  finally { await fixture.close(); }
});
