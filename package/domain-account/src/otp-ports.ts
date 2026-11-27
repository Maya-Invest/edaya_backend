export type SubmissionResult
  = | { status: 'accepted', providerMessageId?: string }
    | { status: 'rejected', reason: string, retryable: boolean }
    | { status: 'uncertain' }

export interface OtpMessage {
  destination: string
  code: string
  locale: 'fr' | 'en'
  validityMinutes: number
  attemptId: string
}

export interface OtpEmailPort {
  sendOtpEmail: (message: OtpMessage) => Promise<SubmissionResult>
}

export interface OtpPhonePort {
  supports: (phone: string) => boolean
  sendOtpPhone: (message: OtpMessage) => Promise<SubmissionResult>
}
