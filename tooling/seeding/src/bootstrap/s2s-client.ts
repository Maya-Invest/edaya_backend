import type { HttpSeedClient } from '../transport/http/client'
import process from 'node:process'
import { resolveDevSeedContext } from '@edaya/fixtures/meta/resolve-dev-seed-context'
import { resolveEdayaSparkS2sApiKeyForSchool } from '@edaya/fixtures/meta/school-profiles'
import { signInSeedAccount } from './auth/http-provisioner'
import { fixtureOperator } from './session/creation-invitation'
import { bootstrapHttpCoreSession } from './session/http-core-session'

export const EDAYA_SPARK_S2S_CLIENT_ID = 'edaya-spark'

export interface VerifyEdayaSparkS2sClientResult {
  status: 'verified' | 'skipped'
  schoolId?: string
  clientId?: string
  reason?: string
}

interface S2sClientRecord {
  id: string
  clientId: string
  schoolId: string
  isActive: boolean
  sparkManaged: boolean
  accessClass: string
}

const platformHeaders = {
  'content-type': 'application/json',
  'x-actor-kind': 'platform',
} as const

export async function verifyEdayaSparkS2sClientHttp(
  client: HttpSeedClient,
  input: { schoolId?: string } = {},
): Promise<VerifyEdayaSparkS2sClientResult> {
  const context = resolveDevSeedContext()
  const schoolId = input.schoolId ?? context.schoolId
  const apiKey = resolveEdayaSparkS2sApiKeyForSchool(schoolId)
  if (!apiKey) {
    return {
      status: 'skipped',
      schoolId,
      reason: `No edaya-spark S2S key fixture for school ${schoolId}`,
    }
  }

  await bootstrapHttpCoreSession(client)

  // Onboarding owns this reserved client. The administration API deliberately
  // rejects manual creation and rotation, including fixed fixture keys.
  const list = await client.withCookieSnapshot(async () => {
    // eslint-disable-next-line dot-notation -- Environment variables use an index signature.
    const operator = fixtureOperator(client) ?? process.env['SEED_PLATFORM_EMAIL']
    if (operator)
      await signInSeedAccount(client, operator)
    return client.jsonRequest<S2sClientRecord[]>(`/core/s2s-clients?schoolId=${encodeURIComponent(schoolId)}`, { headers: platformHeaders })
  })
  if (!list.response.ok)
    throw new Error(`Cannot check the managed Spark client (HTTP ${list.response.status})`)
  if (!list.body?.some(row => row.schoolId === schoolId && row.clientId === EDAYA_SPARK_S2S_CLIENT_ID && row.isActive && row.sparkManaged && row.accessClass === 'read'))
    throw new Error('Onboarding did not provision the managed read-only Spark client')
  return { status: 'verified', schoolId, clientId: EDAYA_SPARK_S2S_CLIENT_ID }
}

export function logVerifiedEdayaSparkS2sClient(result: VerifyEdayaSparkS2sClientResult): void {
  if (result.status === 'skipped') {
    // eslint-disable-next-line no-console -- CLI provisioning status contains no credentials.
    console.log(`EDaya Spark S2S: skipped (${result.reason ?? 'no fixture key'})`)
    return
  }
  // eslint-disable-next-line no-console -- CLI provisioning status contains no credentials.
  console.log(`EDaya Spark S2S: ${result.status} clientId=${result.clientId} school=${result.schoolId}`)
}
