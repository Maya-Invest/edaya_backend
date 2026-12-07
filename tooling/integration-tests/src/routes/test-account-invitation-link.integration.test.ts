import type { InvitationMessage } from '@edaya/core'
import type { components } from '@maya-invest/edaya-api-client/schema'
import type { SQL } from 'drizzle-orm'
import { buildNotifyJobId, createNotifyInvitationDeliveryPort, createNotifyRuntime, createNotifySqlFromDrizzle, recordSchoolPhoneReceipt, sendJob } from '@edaya/adaptor-notify'
import { transactionContext } from '@edaya/adaptor-postgres'
import { createSchoolBootstrapActor, createSystemActorMetadata } from '@edaya/authorization'
import { AccountInvitation, AccountInvitationContactChannel, AccountInvitationStatus, Guardian, SchoolNotificationTemplates, StaffMember, Teacher } from '@edaya/core'
import { MINIMAL_AUTH_FIXTURE_STAFF_ID } from '@edaya/fixtures/meta/dev-auth-fixtures'
import { SEED_SCHOOL_ID } from '@edaya/fixtures/shared/ids'
import { resolveInvitationDispatchRecipient } from '@edaya/service'
import { createSchoolClient } from '@maya-invest/edaya-api-client'
import { expect, it, spyOn } from 'bun:test'
import { createAppRequest, grantAccessControlAssign } from '../support/api-route-harness'
import { describeWithStaffSchool } from '../support/seeded-route-test-context'

describeWithStaffSchool('public invitation codes', (getContext) => {
  it('joins each invited role through the generated client with one addressed message and no OTP', async () => {
    const { app, runtime, application, authHeaders } = getContext()
    await grantAccessControlAssign(application, MINIMAL_AUTH_FIXTURE_STAFF_ID)
    const base = application.forActor(createSchoolBootstrapActor({ schoolId: SEED_SCHOOL_ID, requestId: 'fixture-invite' })).baseService
    const templates = await base.templateService.resolveTemplateDocument(SEED_SCHOOL_ID)
    await application.repositories.schoolNotificationTemplates.save(new SchoolNotificationTemplates({ ...templates, schoolId: SEED_SCHOOL_ID, phonePolicy: { invitation: { allowed: ['whatsapp', 'sms'], default: 'whatsapp' }, business: { allowed: [], default: null } } }))
    const writer = base.invitationDelivery
    const originalMethods = writer.phoneMethods
    const captured: { method: string, message: InvitationMessage }[] = []
    const submit = (method: string) => async (message: InvitationMessage) => {
      expect(transactionContext.getStore()).toBeUndefined()
      captured.push({ method, message })
      return { status: 'accepted' as const, providerMessageId: message.attemptId }
    }
    const sql = createNotifySqlFromDrizzle({
      execute: (query: SQL) => base.atomicExecution.execute(() => (transactionContext.getStore() as { execute: (query: SQL) => Promise<unknown> }).execute(query)),
    })
    const dispatchActor = createSystemActorMetadata({ schoolId: SEED_SCHOOL_ID, requestId: 'fixture-dispatch', systemId: 'invitation-dispatch', reason: 'Resolve current invitation delivery' })
    const runtimeOutbox = createNotifyRuntime({
      sql,
      env: {},
      openInvitationToken: base.invitationSecurity.open,
      webappOrigin: 'https://app.edayaplus.com',
      email: { send: async () => { throw new Error('Unexpected generic transport') } },
      sms: { implemented: true, send: async () => { throw new Error('Unexpected generic transport') } },
      adapters: {
        businessPhone: {},
        invitationEmail: { sendInvitationEmail: submit('email') },
        invitationPhone: { sms: { supports: () => true, sendInvitationPhone: submit('sms') }, whatsapp: { supports: () => true, sendInvitationPhone: submit('whatsapp') } },
      },
      resolveInvitationRecipient: request => resolveInvitationDispatchRecipient(application.forActor(dispatchActor).baseService, request),
    })
    const outbox = createNotifyInvitationDeliveryPort(runtimeOutbox)
    writer.phoneMethods = outbox.phoneMethods
    const delivery = spyOn(writer, 'deliver').mockImplementation(outbox.deliver)
    const deliveredLink = async (id: string) => {
      const job = buildNotifyJobId('invitation', SEED_SCHOOL_ID, id)
      await sendJob(job, runtimeOutbox)
      await sendJob(job, runtimeOutbox)
      const packets = captured.filter(packet => packet.message.invitationId === id)
      expect(packets).toHaveLength(1)
      return packets[0]!.message
    }
    const identity = await runtime.getIdentityRuntime!()
    const otp = spyOn(identity.accounts, 'begin')
    const staffHeaders = await authHeaders()
    const client = (headers: Record<string, string> = {}) => createSchoolClient<components['schemas']>({
      async request<T>(method: string, path: string, options?: { body?: unknown }) {
        const response = await app.request(createAppRequest(path, { method, headers: { 'content-type': 'application/json', 'x-edaya-client': 'native', ...headers }, ...(options?.body ? { body: JSON.stringify(options.body) } : {}) }))
        const body = await response.json()
        if (response.status !== 200)
          throw new Error(`${response.status} ${JSON.stringify(body)}`)
        return body as T
      },
    })
    const credentials: string[] = []
    try {
      expect((await app.request(createAppRequest('/public/invitations/legacy-link'))).status).toBe(404)
      expect((await app.request(createAppRequest('/public/invitations/legacy-link/accept', { method: 'POST', headers: staffHeaders }))).status).toBe(404)
      expect(identity.env.ALLOW_PUBLIC_ACCOUNT_REGISTRATION).not.toBe(true)
      const retired = await app.request(createAppRequest('/core/commands/send-account-invitation', {
        method: 'POST',
        headers: { ...staffHeaders, 'content-type': 'application/json' },
        body: JSON.stringify({ kind: 'student', targetId: 'retired-student', contactValue: 'former@example.test' }),
      }))
      expect(retired.status).toBe(422)
      expect(await application.repositories.accountInvitations.count({ targetId: 'retired-student' })).toBe(0)
      const legacyContact = 'former@example.test'
      const legacyToken = base.invitationSecurity.generate()
      const legacy = new AccountInvitation({
        id: 'retired-invitation',
        schoolId: SEED_SCHOOL_ID,
        kind: 'student',
        targetId: 'retired-student',
        createdByStaffId: MINIMAL_AUTH_FIXTURE_STAFF_ID,
        status: AccountInvitationStatus.Revoked,
        contactChannel: AccountInvitationContactChannel.Email,
        contactValue: legacyContact,
        expiresAt: new Date(Date.now() + 60000),
        tokenHash: base.invitationSecurity.digest(legacyToken),
      })
      await application.repositories.accountInvitations.save(legacy)
      const oldClaim = base.invitationSecurity.seal('invitation-claim', JSON.stringify({
        id: legacy.id,
        redemptionId: crypto.randomUUID(),
        expiresAt: legacy.expiresAt.getTime(),
        register: true,
      }))
      await expect(client().public.verifyInvitationClaim({ token: legacyToken })).rejects.toThrow('invalid_invitation')
      await expect(client().public.completeInvitationClaim({ claim: oldClaim, requestId: crypto.randomUUID() })).rejects.toThrow('invalid_invitation')
      await expect(client(staffHeaders).commands.resendAccountInvitation({ invitationId: legacy.id })).rejects.toThrow('INVITATION_KIND_RETIRED')
      expect(await identity.accounts.invitationAccountExists('email', legacyContact)).toBe(false)
      expect(captured).toHaveLength(0)
      for (const [index, kind] of (['staff', 'teacher', 'guardian'] as const).entries()) {
        const record = { id: `code-invite-${kind}`, schoolId: SEED_SCHOOL_ID, firstName: 'Invited', lastName: kind }
        const phoneMethod = kind === 'teacher' ? 'sms' : kind === 'guardian' ? 'whatsapp' : undefined
        const contact = phoneMethod ? `+225070100000${index}` : `${kind}@code-invite.example`
        if (kind === 'staff')
          await application.repositories.staffMembers.save(new StaffMember({ ...record, notificationEmail: 'business@example.test' }))
        if (kind === 'teacher')
          await application.repositories.teachers.save(new Teacher({ ...record, notificationPhone: '+2250700000011' }))
        if (kind === 'guardian')
          await application.repositories.guardians.save(new Guardian(record))
        const missingContact = await app.request(createAppRequest('/core/commands/send-account-invitation', {
          method: 'POST',
          headers: { ...staffHeaders, 'content-type': 'application/json' },
          body: JSON.stringify({ kind, targetId: record.id, contactChannel: phoneMethod ? 'phone' : 'email', phoneMethod }),
        }))
        expect(missingContact.status).toBe(422)
        expect(await application.repositories.accountInvitations.count({ targetId: record.id })).toBe(0)
        const issued = await client(staffHeaders).commands.sendAccountInvitation({ kind, targetId: record.id, contactValue: contact, contactChannel: phoneMethod ? 'phone' : 'email', phoneMethod })
        expect(captured).toHaveLength(index)
        const delivered = await deliveredLink(issued.invitation.id)
        const token = delivered.invitationToken
        expect(delivered.inviteUrl).toBe(`https://app.edayaplus.com/invite/${kind}/${encodeURIComponent(token)}`)
        expect(captured).toHaveLength(index + 1)
        expect(captured[index]!.message.destination).toBe(contact)
        expect(captured[index]!.method).toBe(phoneMethod ?? 'email')
        expect((await application.repositories.accountInvitations.findById(issued.invitation.id))?.data.deliveryStatus).toBe('submitted')
        if (phoneMethod === 'whatsapp') {
          const attemptId = captured[index]!.message.attemptId
          for (const [receipt, expected] of [['failed', 'failed'], ['failed', 'failed'], ['sent', 'failed'], ['delivered', 'submitted'], ['failed', 'submitted']] as const) {
            await recordSchoolPhoneReceipt(sql, { id: `${attemptId}-${receipt}`, attemptId, messageId: attemptId, destination: contact, status: receipt, timestamp: Date.now() })
            const current = await application.repositories.accountInvitations.findById(issued.invitation.id)
            expect(current?.data.deliveryStatus).toBe(expected)
            expect(current?.isPending()).toBe(true)
          }
        }
        const channel = phoneMethod ? 'phone' : 'email'
        expect(JSON.stringify(issued)).not.toContain(token)
        expect(issued).not.toHaveProperty('token')
        const recipient = client().public
        await expect(recipient.verifyInvitationClaim({ token: `${token}invalid` })).rejects.toThrow('invalid_invitation')
        const review = await recipient.verifyInvitationClaim({ token })
        expect(review).toMatchObject({ kind, action: 'register' })
        expect(await identity.accounts.invitationAccountExists(channel, contact)).toBe(false)
        const request = { claim: review.claim, requestId: crypto.randomUUID() }
        if (index === 1) {
          const wrong = client({ authorization: `Bearer ${credentials[0]}` }).public
          const mismatchReview = await wrong.verifyInvitationClaim({ token })
          expect(mismatchReview.action).toBe('switch_account')
          expect(mismatchReview.currentAccountMaskedContact).toBeTruthy()
          await expect(wrong.completeInvitationClaim(request)).rejects.toThrow('invitation_account_mismatch')
          expect(await identity.accounts.invitationAccountExists(channel, contact)).toBe(false)
        }
        if (kind === 'teacher') {
          const revoke = spyOn(writer, 'revoke').mockImplementationOnce(async () => {
            throw new Error('simulated School rollback after Identity preparation')
          })
          try {
            await expect(recipient.completeInvitationClaim(request)).rejects.toThrow('500')
            expect(await identity.accounts.invitationAccountExists(channel, contact)).toBe(false)
            const fresh = await recipient.verifyInvitationClaim({ token })
            expect(fresh.action).toBe('register')
            request.claim = fresh.claim
            request.requestId = crypto.randomUUID()
            expect((await application.repositories.accountInvitations.findById(issued.invitation.id))?.isPending()).toBe(true)
            expect((await application.repositories.teachers.findById(record.id))?.subjectId).toBeUndefined()
          }
          finally { revoke.mockRestore() }
        }
        if (kind === 'guardian') {
          const finish = spyOn(identity.accounts, 'finishInvitation').mockImplementationOnce(async () => {
            throw new Error('simulated interruption')
          })
          try {
            await expect(recipient.completeInvitationClaim(request)).rejects.toThrow('500')
            expect((await application.repositories.accountInvitations.findById(issued.invitation.id))?.status).toBe(AccountInvitationStatus.Accepted)
          }
          finally { finish.mockRestore() }
          const recovered = await recipient.verifyInvitationClaim({ token })
          expect(recovered.action).toBe('register')
          request.claim = recovered.claim
          request.requestId = crypto.randomUUID()
        }
        const accepted = await recipient.completeInvitationClaim(request)
        credentials.push(accepted.token!)
        expect(accepted.state).toBe('accepted')
        expect(accepted.token).toBeTruthy()
        const session = await identity.accounts.getSession(accepted.token!)
        expect(session.account.identifiers.map(i => i.value)).toEqual([contact])
        expect((await application.repositories.accountInvitations.findById(issued.invitation.id))?.acceptedSubjectId).toBe(session.account.id)
        expect((await recipient.completeInvitationClaim(request)).token).toBe(accepted.token)
        await expect(recipient.verifyInvitationClaim({ token })).rejects.toThrow('invalid_invitation')
      }
      const contact = 'staff@code-invite.example'
      const record = { id: 'another-invited-profile', schoolId: SEED_SCHOOL_ID, firstName: 'Invited', lastName: 'Existing' }
      await application.repositories.guardians.save(new Guardian(record))
      const staff = client(staffHeaders).commands
      const sent = await staff.sendAccountInvitation({ kind: 'guardian', targetId: record.id, contactValue: contact, contactChannel: 'email' })
      const firstToken = (await deliveredLink(sent.invitation.id)).invitationToken
      const recipient = client().public
      const previous = await recipient.verifyInvitationClaim({ token: firstToken })
      expect(previous.action).toBe('sign_in')
      await expect(recipient.completeInvitationClaim({ claim: previous.claim, requestId: crypto.randomUUID() })).rejects.toThrow('sign_in_required')
      const replacement = await staff.resendAccountInvitation({ invitationId: sent.invitation.id })
      await expect(staff.resendAccountInvitation({ invitationId: sent.invitation.id })).rejects.toThrow('INVITATION_STALE_TRANSITION')
      expect(await application.repositories.accountInvitations.count({ targetId: record.id })).toBe(2)
      await expect(recipient.verifyInvitationClaim({ token: firstToken })).rejects.toThrow('invalid_invitation')
      const signed = client({ authorization: `Bearer ${credentials[0]}` }).public
      await expect(signed.completeInvitationClaim({ claim: previous.claim, requestId: crypto.randomUUID() })).rejects.toThrow()
      const freshToken = (await deliveredLink(replacement.invitation.id)).invitationToken
      const review = await signed.verifyInvitationClaim({ token: freshToken })
      expect(review.action).toBe('accept')
      const revoked = await staff.revokeAccountInvitation({ invitationId: replacement.invitation.id })
      expect(JSON.stringify(revoked)).not.toContain(contact)
      expect(JSON.stringify(revoked)).not.toContain('tokenHash')
      await expect(signed.completeInvitationClaim({ claim: review.claim, requestId: crypto.randomUUID() })).rejects.toThrow()
      expect((await application.repositories.guardians.findById(record.id))?.subjectId).toBeUndefined()
      const abandoned = 'abandoned@code-invite.example'
      const pending = await staff.sendAccountInvitation({ kind: 'guardian', targetId: record.id, contactValue: abandoned, contactChannel: 'email' })
      const abandonedToken = (await deliveredLink(pending.invitation.id)).invitationToken
      const abandonedClaim = await recipient.verifyInvitationClaim({ token: abandonedToken })
      const abandonedRequest = { claim: abandonedClaim.claim, requestId: crypto.randomUUID() }
      const interrupted = spyOn(writer, 'revoke').mockImplementationOnce(async () => {
        throw new Error('School rollback')
      })
      try {
        await expect(recipient.completeInvitationClaim(abandonedRequest)).rejects.toThrow('500')
      }
      finally { interrupted.mockRestore() }
      await staff.revokeAccountInvitation({ invitationId: pending.invitation.id })
      await expect(recipient.completeInvitationClaim(abandonedRequest)).rejects.toThrow('INVITATION_REVOKED')
      await expect(recipient.verifyInvitationClaim({ token: abandonedToken })).rejects.toThrow('invalid_invitation')
      expect(await identity.accounts.invitationAccountExists('email', abandoned)).toBe(false)
      expect((await application.repositories.guardians.findById(record.id))?.subjectId).toBeUndefined()
      expect(otp).not.toHaveBeenCalled()
    }
    finally {
      delivery.mockRestore()
      otp.mockRestore()
      writer.phoneMethods = originalMethods
    }
  }, 45000)
}, { env: { ACCOUNT_INVITATIONS_ENABLED: true, ALLOW_PUBLIC_ACCOUNT_REGISTRATION: false } })
