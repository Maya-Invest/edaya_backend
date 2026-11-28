import type {
  NotificationAttemptTrail,
  NotificationChannelTrail,
  NotificationDeliveryTrail,
  NotificationDeliveryTrailKey,
  NotificationInspectionPort,
  NotificationInspectionReadAuditEntry,
} from "@edaya/core";
import type { NotifySql } from "./store/types";
import {
  insertInspectionReadAudit,
  listDeliveryAttempts,
  listInspectionChannels,
  listTransportReceipts,
  lookupInspectionJobs,
} from "./store/queries";

function asDate(value: Date | string): Date {
  return value instanceof Date ? value : new Date(value);
}

function optional(value: string | null | undefined): string | undefined {
  return value ?? undefined;
}

function parseMetadata(raw: string | null): Record<string, unknown> {
  if (!raw)
    return {};
  try {
    const parsed: unknown = JSON.parse(raw);
    return parsed && typeof parsed === "object" && !Array.isArray(parsed) ? parsed as Record<string, unknown> : {};
  }
  catch {
    return {};
  }
}

function parseVariables(raw: unknown): Record<string, string> | undefined {
  if (typeof raw !== "string")
    return undefined;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed))
      return undefined;
    return Object.fromEntries(Object.entries(parsed).map(([key, value]) => [key, String(value)]));
  }
  catch {
    return undefined;
  }
}

/** Reads per channel and per attempt; never merges channels into one status. */
export async function readDeliveryTrails(
  sql: NotifySql,
  keys: ReadonlyArray<NotificationDeliveryTrailKey>,
): Promise<NotificationDeliveryTrail[]> {
  if (!keys.length)
    return [];
  const jobs = await lookupInspectionJobs(sql, keys);
  const jobIds = jobs.map(job => job.idempotency_key);
  const [channels, attempts] = await Promise.all([listInspectionChannels(sql, jobIds), listDeliveryAttempts(sql, jobIds)]);
  const receipts = await listTransportReceipts(sql, attempts.map(attempt => attempt.attempt_id));

  const attemptsByChannel = new Map<string, NotificationAttemptTrail[]>();
  for (const attempt of attempts) {
    const key = `${attempt.job_id}\u0000${attempt.subject_id}\u0000${attempt.channel}`;
    const list = attemptsByChannel.get(key) ?? [];
    list.push({
      attemptId: attempt.attempt_id,
      method: attempt.method,
      destination: attempt.destination,
      status: attempt.status,
      providerMessageId: optional(attempt.provider_message_id),
      reason: optional(attempt.reason),
      transportStatus: optional(attempt.transport_status),
      createdAt: asDate(attempt.created_at),
      updatedAt: asDate(attempt.updated_at),
      receipts: receipts.filter(receipt => receipt.attempt_id === attempt.attempt_id).map(receipt => ({
        receiptId: receipt.receipt_id,
        status: receipt.status,
        destination: receipt.destination,
        providerMessageId: receipt.message_id,
        occurredAt: asDate(receipt.occurred_at),
      })),
    });
    attemptsByChannel.set(key, list);
  }

  return jobs.map((job) => {
    const { templateVariables, locale } = parseMetadata(job.metadata);
    const jobChannels: NotificationChannelTrail[] = channels
      .filter(row => row.idempotency_key === job.idempotency_key)
      .map(row => ({
        subjectId: row.subject_id,
        channel: row.channel,
        status: row.status,
        method: optional(row.method),
        destination: optional(row.destination),
        providerMessageId: optional(row.provider_message_id),
        failureReason: optional(row.failure_reason),
        transportStatus: optional(row.transport_status),
        currentAttemptId: optional(row.attempt_id),
        attempts: attemptsByChannel.get(`${job.idempotency_key}\u0000${row.subject_id}\u0000${row.channel}`) ?? [],
      }));
    return {
      schoolId: job.tenant,
      deliveryId: job.delivery_id,
      eventKey: job.event_key,
      jobStatus: job.status,
      jobFailureReason: optional(job.failure_reason),
      createdAt: asDate(job.created_at),
      updatedAt: asDate(job.updated_at),
      content: {
        title: job.title,
        body: job.body,
        emailSubject: optional(job.email_subject),
        emailBody: optional(job.email_body),
        smsBody: optional(job.sms_body),
      },
      templateVariables: parseVariables(templateVariables),
      locale: typeof locale === "string" ? locale : undefined,
      channels: jobChannels,
    };
  });
}

export async function recordInspectionRead(sql: NotifySql, entry: NotificationInspectionReadAuditEntry): Promise<void> {
  await insertInspectionReadAudit(sql, {
    id: entry.id,
    school_id: entry.schoolId ?? null,
    delivery_id: entry.deliveryId ?? null,
    operation: entry.operation,
    actor_id: entry.actorId,
    actor_kind: entry.actorKind,
    subject_id: entry.subjectId,
    filters: entry.filters ? JSON.stringify(entry.filters) : null,
    result_count: entry.resultCount,
    read_at: entry.readAt,
  });
}

export function createNotifyInspectionPort(sql: NotifySql): NotificationInspectionPort {
  return {
    readDeliveryTrails: keys => readDeliveryTrails(sql, keys),
    recordInspectionRead: entry => recordInspectionRead(sql, entry),
  };
}
