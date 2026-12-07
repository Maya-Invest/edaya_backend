import type { MiddlewareHandler } from 'hono'
import type { DependencyModule } from '@/http/dependency-injection'
import type { AppBindings } from '@/http/types'
import { createDependenciesInjection as createHonoDependenciesInjection } from '@/http/dependency-injection'
import { closeRequestApiRuntime } from '@/runtime/resolve-api-runtime'
import { trackRequestSchoolWork } from '@/runtime/shared/request-school-work'
import { identityClientDependency } from './auth'
import { recordAdministrationUsage } from './record-usage'
import { schoolAppDependency } from './school-app'
import { schoolPolicyDependency } from './school-policy'
import { sessionActorDependency } from './session-actor'

export type { DependencyModule }

export function createDependenciesInjection(
  dependencies: readonly DependencyModule<AppBindings>[],
): MiddlewareHandler<AppBindings> {
  return trackRequestSchoolWork(createHonoDependenciesInjection(dependencies, {
    onRequestComplete: async (c) => {
      await recordAdministrationUsage(c)
      await closeRequestApiRuntime(c)
    },
  }))
}

export const dependenciesInjection = createDependenciesInjection([
  schoolAppDependency,
  identityClientDependency,
  sessionActorDependency,
  schoolPolicyDependency,
])
