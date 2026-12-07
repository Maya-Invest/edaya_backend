/**
 * Read-only view of what the notification adapter recorded for one school delivery.
 * Rows come from `notify.jobs`, `notify.job_recipients`, `notify.delivery_attempts`
 * and `notify.transport_receipts`. Attempt detail cascades with job retention.
 */

export type NotificationReceiptStatus = 'sent' | 'delivered' | 'read' | 'failed'

/** A provider receipt received through a webhook (today only WhatsApp). */
export interface NotificationTransportReceipt {
  receiptId: string
  status: NotificationReceiptStatus | string
  destination: string
  providerMessageId: string
  occurredAt: Date
}

/** One submission attempt to a provider. */
export interface NotificationAttemptTrail {
  attemptId: string
  method: string
  destination: string
  status: string
  providerMessageId?: string
  reason?: string
  transportStatus?: string
  createdAt: Date
  updatedAt: Date
  receipts: NotificationTransportReceipt[]
}

/**
 * Current state of one channel for one login. `channel` is the adapter key:
 * `email`, `sms` (phone; `method` tells SMS or WhatsApp) or `push:<app>:<installation>`.
 */
export interface NotificationChannelTrail {
  subjectId: string
  channel: string
  status: string
  method?: string
  destination?: string
  providerMessageId?: string
  failureReason?: string
  transportStatus?: string
  currentAttemptId?: string
  attempts: NotificationAttemptTrail[]
}

export interface NotificationDeliveryTrail {
  schoolId: string
  deliveryId: string
  eventKey: string
  jobStatus: string
  jobFailureReason?: string
  createdAt: Date
  updatedAt: Date
  /** Rendered content as stored on the job today. */
  content: {
    title: string
    body: string
    emailSubject?: string
    emailBody?: string
    smsBody?: string
  }
  /** WhatsApp/template parameters stored with the job, when any. */
  templateVariables?: Record<string, string>
  /** Resolved language, when the job recorded one. */
  locale?: string
  channels: NotificationChannelTrail[]
}

export interface NotificationDeliveryTrailKey {
  schoolId: string
  deliveryId: string
}

/** One row of `notification_inspection_read_audit`. */
export interface NotificationInspectionReadAuditEntry {
  id: string
  /** Absent for a cross-school platform list. */
  schoolId?: string
  /** Absent for list reads. */
  deliveryId?: string
  operation: 'list' | 'detail'
  actorId: string
  actorKind: string
  subjectId: string
  filters?: Record<string, unknown>
  resultCount: number
  readAt: Date
}

export interface NotificationInspectionPort {
  readDeliveryTrails: (keys: ReadonlyArray<NotificationDeliveryTrailKey>) => Promise<NotificationDeliveryTrail[]>
  recordInspectionRead: (entry: NotificationInspectionReadAuditEntry) => Promise<void>
}
