export interface SmsSendInput {
  to: string
  body: string
  idempotencyKey: string
}

export type SmsTransportResult
  = | { status: 'accepted', providerMessageId: string }
    | { status: 'rejected', reason: string, retryable: boolean }
    | { status: 'uncertain' }

export interface SmsTransportPort {
  readonly implemented: boolean
  send: (input: SmsSendInput) => Promise<SmsTransportResult>
}

/** Opaque, reversible reference; legacy and non-SMS references remain untouched. */
export function smsMessageReference(providerId: string, messageId: string): string {
  return `sms:v1:${JSON.stringify([providerId, messageId])}`
}
