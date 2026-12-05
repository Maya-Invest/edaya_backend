/* eslint-disable dot-notation -- Environment variables use an index signature. */
import type { HttpSeedClient } from '../../transport/http/client'
import { readFile } from 'node:fs/promises'
import process from 'node:process'
import { setTimeout as delay } from 'node:timers/promises'
import { signInSeedAccount } from '../auth/http-provisioner'

const headers = { 'content-type': 'application/json' }
const platform = { ...headers, 'x-actor-kind': 'platform' }

export function fixtureOperator(client: HttpSeedClient): string | undefined {
  if (!process.env['EDAYA_FIXTURE_SETTLE_TOKEN'] || !['127.0.0.1', 'localhost', '[::1]'].includes(new URL(client.origin).hostname))
    return undefined
  return process.env['EDAYA_FIXTURE_PLATFORM_EMAIL']
}

/** Only an owned loopback fixture may issue and redeem its own captured mail. */
export async function seedCreationInvitation(client: HttpSeedClient, email: string, variable = 'SEED_CREATION_INVITATION_ID'): Promise<string> {
  const operator = fixtureOperator(client)
  const mailbox = process.env['EDAYA_TEST_OTP_FILE']
  if (!operator || !mailbox) {
    const admitted = process.env[variable]
    if (admitted)
      return admitted
    throw new Error(`Accept a school creation invitation as the seed owner and set ${variable}.`)
  }
  const since = Date.now()
  const id = await client.withCookieSnapshot(async () => {
    await signInSeedAccount(client, operator)
    const admission = await client.request('/core/platform/me', { headers: platform })
    if (!admission.ok)
      throw new Error(`Fixture platform admission failed (${admission.status})`)
    const issued = await client.jsonRequest<{ id: string }>('/core/platform/creation-invitations/issue', {
      method: 'POST',
      headers: platform,
      body: JSON.stringify({ requestId: crypto.randomUUID(), email, locale: 'en' }),
    })
    if (!issued.response.ok || !issued.body?.id)
      throw new Error(`Fixture invitation failed (${issued.response.status})`)
    return issued.body.id
  })
  for (let attempt = 0; attempt < 100; attempt++) {
    const messages = (await readFile(mailbox, 'utf8')).trim().split('\n').filter(Boolean)
    for (const line of messages.reverse()) {
      const mail = JSON.parse(line)
      if (mail.channel !== 'invitation_email' || mail.role !== 'school-creation' || mail.destination !== email || mail.deliveredAt < since)
        continue
      const review = await client.jsonRequest<{ claim: string }>('/public/invitation-claims/verify', {
        method: 'POST',
        headers,
        body: JSON.stringify({ token: mail.token }),
      })
      if (!review.response.ok || !review.body?.claim)
        throw new Error(`Fixture invitation review failed (${review.response.status})`)
      const result = await client.jsonRequest<{ state: string, creationInvitationId: string }>('/public/invitation-claims/complete', {
        method: 'POST',
        headers,
        body: JSON.stringify({ requestId: crypto.randomUUID(), claim: review.body.claim }),
      })
      if (!result.response.ok || result.body?.state !== 'accepted' || result.body.creationInvitationId !== id)
        throw new Error(`Fixture invitation acceptance failed (${result.response.status})`)
      return id
    }
    await delay(100)
  }
  throw new Error('School creation invitation did not reach the fixture mailbox')
}
