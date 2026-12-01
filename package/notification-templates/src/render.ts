const TEMPLATE_VARIABLE_PATTERN = /\{\{(\w+)\}\}/g

/** Minimal `{{key}}` substitution; unknown keys are left unchanged. */
export function renderTemplateString(template: string, variables: Record<string, string>): string {
  return template.replace(TEMPLATE_VARIABLE_PATTERN, (match, key: string) => variables[key] ?? match)
}

/** Names of every `{{key}}` placeholder used in a template. */
export function templateVariables(template: string): string[] {
  return [...template.matchAll(TEMPLATE_VARIABLE_PATTERN)].map(match => match[1]!)
}

export function escapeHtml(value: string): string {
  return value
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
}

const GSM_BASIC = new Set('@£$¥èéùìòÇ\nØø\rÅåΔ_ΦΓΛΩΠΨΣΘΞÆæßÉ !"#¤%&\'()*+,-./0123456789:;<=>?¡ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÑÜ§¿abcdefghijklmnopqrstuvwxyzäöñüà')
const GSM_EXTENSION = new Set('^{}\\[~]|€\f')

/** Maximum SMS segments each message family may use with typical values, in every language. */
export const SMS_SEGMENT_BUDGET = { otp: 1, event: 3, invitation: 3 } as const

export interface SmsSegmentInfo {
  encoding: 'gsm7' | 'ucs2'
  /** Length in encoding units (GSM-7 septets or UTF-16 code units). */
  length: number
  segments: number
}

/** Encoding and segment count for one SMS body, following GSM 03.38 concatenation limits. */
export function smsSegments(text: string): SmsSegmentInfo {
  let septets = 0
  for (const char of text) {
    if (GSM_BASIC.has(char)) {
      septets += 1
    }
    else if (GSM_EXTENSION.has(char)) {
      septets += 2
    }
    else {
      const length = text.length
      return { encoding: 'ucs2', length, segments: length <= 70 ? 1 : Math.ceil(length / 67) }
    }
  }
  return { encoding: 'gsm7', length: septets, segments: septets <= 160 ? 1 : Math.ceil(septets / 153) }
}
