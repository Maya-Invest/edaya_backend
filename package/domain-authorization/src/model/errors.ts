import { AuthorizationError, AuthorizationErrorCode } from '@edaya/core'

export { AuthorizationError, AuthorizationErrorCode } from '@edaya/core'

export function denyResourceAccess(): never {
  throw new AuthorizationError(AuthorizationErrorCode.Forbidden)
}
