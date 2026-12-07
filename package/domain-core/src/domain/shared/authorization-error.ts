/**
 * Access denial raised by policies and by tenant-bound persistence.
 *
 * Lives in core so adaptors can deny access without depending on
 * `@edaya/authorization`, which re-exports this same class.
 */
export enum AuthorizationErrorCode {
  Forbidden = 'forbidden',
}

export class AuthorizationError extends Error {
  readonly code: AuthorizationErrorCode

  constructor(code: AuthorizationErrorCode, message = 'Operation is not permitted') {
    super(message)
    this.name = 'AuthorizationError'
    this.code = code
  }
}
