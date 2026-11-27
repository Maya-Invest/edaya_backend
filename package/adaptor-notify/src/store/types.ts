export interface NotifySql {
  query: <T>(sql: string, params?: unknown[]) => Promise<T[]>;
  execute: (sql: string, params?: unknown[]) => Promise<void>;
  close: () => Promise<void>;
}

export interface NotifyRecipientRow {
  subject_id: string;
  tenant: string;
  email: string | null;
  phone: string | null;
  display_name: string | null;
  locale: string | null;
  allows_notifications: boolean;
  channel_email: boolean;
  channel_push: boolean;
  channel_sms: boolean;
  phone_method_unavailable?: boolean;
  phone_method?: "sms" | "whatsapp";
  recipient_kind: string | null;
  recipient_id: string | null;
}

export interface NotifyDeviceRow {
  app_id: string;
  installation_id: string;
  profile_kind: string;
  profile_id: string;
  tenant: string;
  subject_id: string;
  provider: string;
  token: string;
}

export interface NotifyJobRow {
  payload_version: number;
  attempts: number;
  delivery_id: string;
  idempotency_key: string;
  tenant: string;
  job_kind: string;
  event_key: string;
  title: string;
  body: string;
  email_subject: string | null;
  email_body: string | null;
  sms_body: string | null;
  metadata: string | null;
  status: string;
  provider_message_id: string | null;
  failure_reason: string | null;
  updated_at: Date | string;
}

export interface NotifyJobRecipientRow {
  method?: string;
  attempt_id?: string;
  destination?: string;
  idempotency_key: string;
  subject_id: string;
  channel: string;
  status: string;
  provider_message_id: string | null;
  failure_reason: string | null;
}
