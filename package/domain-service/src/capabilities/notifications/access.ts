// The capability's only entry point to @edaya/authorization; a policy change touches this file, not every use case.
export { AccessPolicies, ActorAssuranceLevel, AuthorizationError, createAccessPolicies, createGuardianActorMetadata, createStaffActorMetadata, createSystemActorMetadata, createTeacherActorMetadata, denyResourceAccess, isSchoolScopedActor, PlatformPolicies } from '@edaya/authorization'
export type { ActorMetadata, SchoolScopedActorMetadata } from '@edaya/authorization'
