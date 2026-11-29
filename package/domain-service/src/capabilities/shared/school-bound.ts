import type { BaseRepositoryInterface } from '@edaya/core'
import { denyResourceAccess } from '@edaya/authorization'

/** Tenant-bound view of a repository. Fails closed when the repository cannot enforce school ownership. */
export function schoolBound<T>(repository: BaseRepositoryInterface<T>, schoolId: string): BaseRepositoryInterface<T> {
  return repository.forSchool?.(schoolId) ?? denyResourceAccess()
}
