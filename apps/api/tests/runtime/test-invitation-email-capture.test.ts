import type { EmailSendInput } from '@edaya/core'
import { CloudflareInvitationEmail } from '@edaya/adaptor-cloudflare-email'
import { AccountInvitationKind } from '@edaya/core'
import { expect, test } from 'bun:test'
import { capturedInvitationEmail } from '@/identity/testing/invitation-email'

test('recipient mailbox captures exact tokens from rendered English and French invitation emails', async () => {
  const sent: EmailSendInput[] = []
  const sender = new CloudflareInvitationEmail({ async send(input) {
    sent.push(input)
    return { providerMessageId: 'captured' }
  } }, { email: 'sender@example.test' })
  const token = 'test-invitation_token-1234567890'
  for (const locale of ['en', 'fr'] as const) {
    for (const role of ['staff', 'teacher', 'guardian', 'school-creation', 'school-ownership']) {
      const suffix = role.startsWith('school-') ? `link#token=${token}` : token
      const inviteUrl = `https://school.example.test/invite/${role}/${suffix}`
      await sender.sendInvitationEmail({ destination: 'recipient@example.test', attemptId: `${locale}-${role}`, invitationId: 'invite', locale, schoolName: 'School', inviteeName: 'Recipient', actorKind: AccountInvitationKind.Staff, invitationToken: token, inviteUrl, expiresAt: '2030-01-01', subject: 'Invitation', body: '<p>Welcome</p>' })
      expect(capturedInvitationEmail(sent.at(-1)?.text)).toEqual({ inviteUrl, role, token })
    }
  }
  expect(capturedInvitationEmail('No invitation URL')).toBeUndefined()
  expect(capturedInvitationEmail('https://school.example.test/invite/school-creation/link.')).toBeUndefined()
})
