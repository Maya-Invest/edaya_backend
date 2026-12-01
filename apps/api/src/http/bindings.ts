import type { ActorMetadata } from '@edaya/authorization'

import type { PinoLogger } from 'hono-pino'
import type { IdentityClient } from '../identity/server/index'
import type { ApiSchoolApplication } from '@/lib/school-api/application'
import type { Environment } from '@/runtime/shared/env/schema'
import type { ApiRuntime } from '@/runtime/types'

export interface AppBindings {
  Bindings: Environment
  Variables: {
    logger: PinoLogger
    apiRuntime?: ApiRuntime
    schoolWorkCommitted?: boolean
    schoolApp: ApiSchoolApplication
    identityClient: IdentityClient
    actor: ActorMetadata | null
  }
}
