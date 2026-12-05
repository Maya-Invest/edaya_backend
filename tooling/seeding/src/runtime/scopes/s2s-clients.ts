import type { HttpSeedRuntimeContext, RunHttpDevSeedsResults } from '../types'
import {
  logVerifiedEdayaSparkS2sClient,
  verifyEdayaSparkS2sClientHttp,
} from '../../bootstrap/s2s-client'
import { createEmptyHttpSeedResults } from '../helpers'

export async function runS2sClientsScope(ctx: HttpSeedRuntimeContext): Promise<RunHttpDevSeedsResults> {
  const result = await verifyEdayaSparkS2sClientHttp(ctx.client, {
    schoolId: ctx.seedContext.schoolId,
  })
  logVerifiedEdayaSparkS2sClient(result)
  return createEmptyHttpSeedResults()
}
