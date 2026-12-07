export const STAFF_PROFILE_ROLES = [
  'directeur',
  'deputy_director',
  'studies_director',
  'educateur',
  'cpe',
  'secretary',
  'accountant',
  'it_admin',
] as const

export type BuiltinStaffProfileRole = (typeof STAFF_PROFILE_ROLES)[number]
export type StaffProfileRole = BuiltinStaffProfileRole | (string & {})

export const DEFAULT_STAFF_ROLE_DEFINITIONS: readonly { code: BuiltinStaffProfileRole, name: string }[] = [
  { code: 'directeur', name: 'Directeur' },
  { code: 'deputy_director', name: 'Directeur adjoint' },
  { code: 'studies_director', name: 'Directeur des études' },
  { code: 'educateur', name: 'Éducateur' },
  { code: 'cpe', name: 'CPE' },
  { code: 'secretary', name: 'Secrétaire' },
  { code: 'accountant', name: 'Comptable' },
  { code: 'it_admin', name: 'Administrateur informatique' },
]

export function isStaffProfileRole(value: string): value is BuiltinStaffProfileRole {
  return (STAFF_PROFILE_ROLES as readonly string[]).includes(value)
}
