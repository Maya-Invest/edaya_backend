import { Permission } from './permission'

export const ALL_PLATFORM_PERMISSIONS = [
  Permission.PLATFORM_SCHOOL_READ,
  Permission.PLATFORM_SCHOOL_MANAGE,
  Permission.PLATFORM_SETTINGS_READ,
  Permission.PLATFORM_SETTINGS_MANAGE,
  Permission.PLATFORM_ORGANIZATION_READ,
  Permission.PLATFORM_ORGANIZATION_MANAGE,
  Permission.PLATFORM_INVITATION_READ,
  Permission.PLATFORM_INVITATION_MANAGE,
  Permission.PLATFORM_SUPPORT_READ,
  Permission.PLATFORM_SUPPORT_MANAGE,
  Permission.PLATFORM_SUPPORT_ACCESS,
  Permission.PLATFORM_ACCOUNT_READ,
  Permission.PLATFORM_ACCOUNT_SESSIONS_REVOKE,
  Permission.PLATFORM_AUDIT_READ,
  Permission.PLATFORM_OPERATIONS_READ,
  Permission.PLATFORM_OPERATIONS_RETRY,
  Permission.PLATFORM_ANALYTICS_READ,

  Permission.PLATFORM_USER_READ,
  Permission.PLATFORM_USER_MANAGE,
  Permission.S2S_CLIENT_READ,
  Permission.S2S_CLIENT_MANAGE,
  Permission.PLATFORM_NOTIFICATION_LOG_READ,
] as const

export type PlatformAction = typeof ALL_PLATFORM_PERMISSIONS[number]

export function isPlatformPermission(value: string): value is PlatformAction {
  return (ALL_PLATFORM_PERMISSIONS as readonly string[]).includes(value)
}

export const S2S_ACCESS_CLASSES = ['read', 'write'] as const
export type S2sAccessClass = (typeof S2S_ACCESS_CLASSES)[number]

export function isS2sAccessClass(value: string): value is S2sAccessClass {
  return value === 'read' || value === 'write'
}
