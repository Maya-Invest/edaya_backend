// The capability's only entry point to @edaya/authorization; a policy change touches this file, not every use case.
export { ACCOUNTANT_PERMISSIONS, ActorAssuranceLevel, AuthorizationError, AuthorizationErrorCode, COORDINATOR_PERMISSIONS, createSchoolBootstrapActor, createStaffActorMetadata, denyResourceAccess, provisionEdayaSparkReadS2sClient, requireActorSchoolId } from '@edaya/authorization'
export type { ActorMetadata, EdayaSparkS2sKeyMode } from '@edaya/authorization'
