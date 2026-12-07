import type { SchoolRepositories } from '../../ports/school-repositories'
import { Permission } from '@edaya/core'

export async function staffInvitationRequiresTotp(repos: Pick<SchoolRepositories, 'schools' | 'staffAssignments' | 'staffPermissionAssignments'>, schoolId: string, staffId: string): Promise<boolean> {
  if ((await repos.schools.findById(schoolId))?.pendingOwnerStaffId === staffId)
    return true
  const elevated = [Permission.ACCESS_CONTROL_MANAGE, Permission.SCHOOL_LIFECYCLE_MANAGE]
  const now = new Date()
  const grants = await repos.staffPermissionAssignments.list({ staffId, status: 'active', permission: { $in: elevated } })
  if (grants.some(grant => (!grant.startsAt || grant.startsAt <= now) && (!grant.endsAt || grant.endsAt > now)))
    return true
  const assignments = await repos.staffAssignments.list({ staffId })
  return assignments.some(assignment => assignment.permissions.some(permission => elevated.includes(permission)))
}
