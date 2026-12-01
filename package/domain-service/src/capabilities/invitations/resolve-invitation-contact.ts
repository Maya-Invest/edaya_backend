import type { Guardian, StaffMember, Teacher } from '@edaya/core'

export function normalizeInvitationEmail(value: string | undefined): string | undefined {
  const trimmed = value?.trim().toLowerCase()
  return trimmed && trimmed.length <= 254 && /^[^\s@]+@[^\s@][^\s.@]*\.[^\s@]+$/.test(trimmed) ? trimmed : undefined
}

export function normalizeInvitationPhone(value: string | undefined): string | undefined {
  const normalized = value?.trim().replace(/[ ().-]/g, '')
  return normalized && /^\+[1-9]\d{6,14}$/.test(normalized) ? normalized : undefined
}

export function resolveInviteeDisplayName(entity: StaffMember | Guardian | Teacher): string {
  return `${entity.firstName} ${entity.lastName}`.trim()
}
