import type { EmailSendInput, EmailTransportPort } from '@edaya/core'

export class EmailSubmissionRejected extends Error {
  constructor(message: string, readonly retryable = false) { super(message) }
}

export interface CloudflareEmailBinding {
  send: (message: {
    to: string
    from: { email: string, name?: string } | string
    subject: string
    html?: string
    text?: string
  }) => Promise<void | { messageId?: string }>
}

const PERMANENT_REJECTION_PATTERN = /\b(?:4\d\d|invalid recipient|rejected|bounce|suppressed|unroutable|not verified|sender not allowed)\b/i

function recipientDomain(address: string): string {
  const at = address.lastIndexOf('@')
  return at >= 0 ? address.slice(at + 1).toLowerCase() : 'unknown'
}

export function createCloudflareEmailTransport(binding: CloudflareEmailBinding): EmailTransportPort {
  return {
    async send(input: EmailSendInput) {
      try {
        const response = await binding.send({
          to: input.to,
          from: input.from,
          subject: input.subject,
          html: input.html,
          text: input.text,
        })
        return { providerMessageId: response?.messageId }
      }
      catch (error) {
        const message = error instanceof Error ? error.message : String(error)
        console.error(JSON.stringify({
          event: 'cloudflare_email_send_failed',
          recipientDomain: recipientDomain(input.to),
          errorName: error instanceof Error ? error.name : 'UnknownError',
          errorMessage: message,
        }))
        if (error instanceof EmailSubmissionRejected)
          throw error
        if (PERMANENT_REJECTION_PATTERN.test(message))
          throw new EmailSubmissionRejected(message, false)
        throw error
      }
    },
  }
}
