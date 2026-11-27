import type {
  InvitationDeliveryInput,
  NotificationDeliveryStatusLookup,
  NotificationDeliveryStatusQuery,
  NotificationEnqueueInput,
  RegisterPushDeviceInput,
  UnregisterPushDeviceInput,
} from "@edaya/core";
import type { NotifyWriter } from "./runtime";
import { NotifySendError } from "./errors";
import { buildInvitationRecipientId, buildNotifyJobId, normalizeEmail } from "./ids";
import {
  cancelJob,
  deleteCommandRecipient,
  deleteDevice,
  insertJobIfAbsent,
  lookupJobRecipients,
  upsertCommandRecipient,
  upsertDevice,
  upsertJobRecipient,
} from "./store/queries";

function schoolJobMetadata(input: NotificationEnqueueInput): string {
  return JSON.stringify({
    ...input.metadata,
    ...(input.variables ? { templateVariables: JSON.stringify(input.variables) } : {}),
    enableEmail: String(input.enableEmail ?? true),
    enablePush: String(input.enablePush ?? true),
    enableSms: String(input.enableSms ?? false),
  });
}

export async function enqueueSchoolNotification(
  runtime: NotifyWriter,
  input: NotificationEnqueueInput,
): Promise<void> {
  const subjectIds = input.recipients
    .map(recipient => recipient.subjectId)
    .filter((value): value is string => Boolean(value));
  if (subjectIds.length === 0) {
    return;
  }

  const { created } = await insertJobIfAbsent(runtime.sql, {
    idempotency_key: buildNotifyJobId("school", input.schoolId, input.idempotencyKey),
    tenant: input.schoolId,
    job_kind: "school",
    delivery_id: input.idempotencyKey,
    event_key: input.eventKey,
    title: input.title,
    body: input.body,
    email_subject: input.emailSubject ?? input.title,
    email_body: input.emailBody ?? input.body,
    sms_body: input.smsBody ?? null,
    metadata: schoolJobMetadata(input),
  });
  if (!created) {
    return;
  }

  for (const subjectId of subjectIds) {
    await upsertJobRecipient(runtime.sql, {
      idempotency_key: buildNotifyJobId("school", input.schoolId, input.idempotencyKey),
      subject_id: subjectId,
      channel: "queued",
      status: "pending",
      provider_message_id: null,
      failure_reason: null,
    });
  }
  // The durable job and recipients commit with the school transaction.
  // The scheduled dispatcher delivers them after commit.
}

export async function cancelSchoolNotification(
  runtime: NotifyWriter,
  idempotencyKey: string,
  schoolId: string,
): Promise<void> {
  await cancelJob(runtime.sql, buildNotifyJobId("school", schoolId, idempotencyKey), schoolId);
}

export async function registerSchoolPushDevice(
  runtime: NotifyWriter,
  input: RegisterPushDeviceInput,
): Promise<void> {
  await upsertDevice(runtime.sql, {
    app_id: input.appId,
    installation_id: input.installationId,
    profile_kind: input.profileKind,
    profile_id: input.profileId,
    tenant: input.schoolId,
    subject_id: input.subjectId,
    provider: input.provider,
    token: input.token,
  });
}

export async function unregisterSchoolPushDevice(
  runtime: NotifyWriter,
  input: UnregisterPushDeviceInput,
): Promise<void> {
  await deleteDevice(runtime.sql, input.subjectId, input.provider, input.schoolId, input.appId, input.installationId);
}

export async function lookupSchoolDeliveryStatuses(
  runtime: NotifyWriter,
  deliveries: ReadonlyArray<NotificationDeliveryStatusQuery>,
): Promise<Map<string, NotificationDeliveryStatusLookup>> {
  const result = new Map<string, NotificationDeliveryStatusLookup>();
  const rows = await lookupJobRecipients(runtime.sql, deliveries);
  for (const query of deliveries) {
    const matches = rows.filter(row =>
      row.idempotency_key === buildNotifyJobId("school", query.schoolId, query.deliveryId) && row.subject_id === query.subjectId && row.channel !== "queued",
    );
    const read = matches.find(row => row.status === "read");
    const sent = matches.find(row => row.status === "sent");
    const failed = matches.find(row => ["failed", "rejected", "uncertain"].includes(row.status));
    const cancelled = matches.find(row => row.status === "cancelled");
    const chosen = read ?? sent ?? failed ?? cancelled;
    if (!chosen) {
      continue;
    }
    const normalizedStatus = ["rejected", "uncertain"].includes(chosen.status) ? "failed" : chosen.status;
    if (normalizedStatus !== "sent" && normalizedStatus !== "failed" && normalizedStatus !== "cancelled" && normalizedStatus !== "read") {
      continue;
    }
    result.set(query.deliveryId, {
      status: normalizedStatus,
      providerMessageId: chosen.provider_message_id ?? undefined,
      failureReason: chosen.failure_reason ?? (chosen.status === "uncertain" ? "DELIVERY_UNCERTAIN" : undefined),
    });
  }
  return result;
}

export async function deliverInvitation(
  runtime: NotifyWriter,
  input: InvitationDeliveryInput,
): Promise<void> {
  if (input.contactChannel !== "email" && input.contactChannel !== "phone")
    throw new NotifySendError("INVITATION_CHANNEL_UNSUPPORTED");
  if (input.contactChannel === "phone" && !(runtime.invitationPhones ? runtime.invitationPhones[input.phoneMethod ?? "sms"]?.supports(input.contactValue) : runtime.sms.implemented))
    throw new NotifySendError("SMS_TRANSPORT_UNIMPLEMENTED");

  const subjectId = buildInvitationRecipientId(input.invitationId);
  const jobId = buildNotifyJobId("invitation", input.schoolId, input.invitationId);
  const email = input.contactChannel === "email" ? normalizeEmail(input.contactValue) : null;
  const phone = input.contactChannel === "phone" ? input.contactValue : null;
  await upsertCommandRecipient(runtime.sql, {
    subject_id: subjectId,
    tenant: input.schoolId,
    email,
    phone,
    display_name: input.displayName,
    locale: null,
    allows_notifications: true,
    channel_email: input.contactChannel === "email",
    channel_push: false,
    channel_sms: input.contactChannel === "phone",
    recipient_kind: input.actorKind,
    recipient_id: input.invitationId,
  });
  await insertJobIfAbsent(runtime.sql, {
    idempotency_key: jobId,
    tenant: input.schoolId,
    job_kind: "invitation",
    delivery_id: input.invitationId,
    event_key: "account_invitation",
    title: input.emailSubject ?? input.smsBody ?? "Invitation",
    body: input.emailBody ?? input.smsBody ?? "",
    email_subject: input.emailSubject ?? null,
    email_body: input.emailBody ?? null,
    sms_body: input.smsBody ?? null,
    metadata: JSON.stringify({
      encryptedToken: input.encryptedToken,
      contactChannel: input.contactChannel,
      phoneMethod: input.phoneMethod ?? "sms",
      schoolName: input.schoolName ?? "",
      locale: input.locale ?? "fr",
      actorKind: input.actorKind,
      inviteeName: input.displayName,
      expiresAt: input.expiresAt.toISOString(),
    }),
  });
  await upsertJobRecipient(runtime.sql, {
    idempotency_key: jobId,
    subject_id: subjectId,
    channel: "queued",
    status: "pending",
    provider_message_id: null,
    failure_reason: null,
  });
  // The invitation and durable intent commit together. The shared dispatcher
  // resolves the current invitation before contacting the provider after commit.
}

export async function revokeInvitation(runtime: NotifyWriter, invitationId: string, schoolId: string): Promise<void> {
  await cancelJob(runtime.sql, buildNotifyJobId("invitation", schoolId, invitationId), schoolId);
  await deleteCommandRecipient(runtime.sql, buildInvitationRecipientId(invitationId), schoolId);
}
