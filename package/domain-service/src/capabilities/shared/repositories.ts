import type { AuthorizationRepositories } from '@edaya/authorization'
import type { SchoolRepositories } from '../../ports/school-repositories'

/** Anything that carries repositories: the base service, a handler context, the application. */
export interface RepositoryOwner<Key extends keyof SchoolRepositories = keyof SchoolRepositories> {
  readonly repositories: Pick<SchoolRepositories, Key>
}

/** What a function that builds its own `AccessPolicies` reads: every authorization repository plus the listed extras. */
export type AccessRepositories<Key extends keyof SchoolRepositories = never> = AuthorizationRepositories & Pick<SchoolRepositories, Key>

/**
 * Declares the repositories a capability function reads. At runtime it returns the owner's bundle unchanged;
 * the narrowed type stops the function from reaching any repository it has not listed.
 */
export function repositoriesOf<const Key extends keyof SchoolRepositories>(owner: RepositoryOwner<NoInfer<Key>>, _keys: readonly Key[]): Pick<SchoolRepositories, Key> {
  return owner.repositories
}

/** `repositoriesOf` for functions that check access themselves, so they also read the authorization repositories. */
export function accessRepositoriesOf<const Key extends keyof SchoolRepositories = never>(owner: RepositoryOwner<NoInfer<Key> | keyof AuthorizationRepositories>, _keys: readonly Key[] = []): AccessRepositories<Key> {
  return owner.repositories
}
