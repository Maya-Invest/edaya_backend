// The capability's only entry point to @edaya/authorization; a policy change touches this file, not every use case.
export { createSystemActorMetadata, denyResourceAccess, resolveAuditActorId } from '@edaya/authorization'
export type { AccessPolicies, SchoolScopedActorMetadata } from '@edaya/authorization'
