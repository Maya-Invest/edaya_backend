import type { InvitationEvidence, InvitationPreparation, InvitationRegistration, InvitationSession } from './invitation-registration'
import type { Account, AuthChallenge, AuthOutcome, AuthSession, DeliveryReceipt, IdentifierKind, OtpChannel, PendingAuth, PrimaryEvidence, RegistrationOffer, TeacherScope } from './model'
import type { AccountRepositoryPort, AccountSecurityPort, AuthenticationProviderPort, EmailRegistrationPolicy, PhoneAuthPort, PrivilegedAccountPolicyPort } from './ports'
import type { AcceptedTerms, TermsAcceptanceInput, TermsLocale, TermsPolicyPort } from './terms'
import { AuthError, normalizeIdentifier } from './model'

const FIVE_MINUTES = 300000
/** Owns Account policy. Provider sessions and identities never confer business access. */
export class AccountService {
  constructor(private readonly repository: AccountRepositoryPort, private readonly provider: AuthenticationProviderPort, private readonly crypto: AccountSecurityPort, private readonly policy: PrivilegedAccountPolicyPort, private readonly now: () => number = Date.now, private readonly localFixtures = false, private readonly phone?: PhoneAuthPort, private readonly terms?: TermsPolicyPort, private readonly registrationPolicy: EmailRegistrationPolicy = async () => ({ eligible: false }), private readonly teacherCodes?: { lookup: (code: string) => Promise<(TeacherScope & { accountId: string }) | undefined>, eligible: (scope: TeacherScope, accountId: string) => Promise<boolean> }, private readonly emailEnabled = true) { }
  // Expected failures commit attempt counters; infrastructure failures roll back.
  private async atomic<T>(work: () => Promise<T>): Promise<T> {
    const result = await this.repository.transaction(async () => {
      try {
        return { value: await work() }
      }
      catch (error) {
        if (error instanceof AuthError)
          return { error }
        throw error
      }
    })
    if ('error' in result)
      throw result.error
    return result.value
  }

  async allowInvitationVerification(contact: string, ip: string) {
    await this.atomic(async () => {
      const address = await this.repository.quota(`invite-ip:${await this.crypto.digest(ip)}`, 60, 900, this.now())
      const recipient = await this.repository.quota(`invite-contact:${await this.crypto.digest(contact)}`, 10, 900, this.now())
      if (!address || !recipient)
        throw new AuthError('rate_limited', 429)
    })
  }

  canSignInWithContact(kind: IdentifierKind, value: string): boolean {
    const normalized = normalizeIdentifier(kind, value)
    return kind === 'email' ? this.emailEnabled : this.phoneMethods(normalized).length > 0
  }

  async invitationAccountExists(kind: IdentifierKind, value: string) {
    const account = await this.repository.find(kind, value)
    return !!account && account.status !== 'pending_invitation'
  }

  async hasPreparedInvitationSubject(kind: IdentifierKind, value: string, subjectId: string) {
    const account = await this.repository.find(kind, value)
    return account?.status === 'pending_invitation' && account.id === subjectId
  }

  async prepareInvitation(evidence: InvitationEvidence, acceptance?: TermsAcceptanceInput, authenticatorCode?: string): Promise<InvitationPreparation> {
    if (authenticatorCode && evidence.requiresMfa && !await this.atomic(() => this.repository.quota(`invite-enroll:${evidence.redemptionId}`, 5, 900, this.now())))
      throw new AuthError('rate_limited', 429)
    return this.atomic(async () => {
      const { redemptionId, requestId, kind, value, expiresAt, requiresMfa } = evidence
      if (expiresAt <= this.now())
        throw new AuthError('invitation_expired', 410)
      const previous = await this.repository.invitationRegistration(redemptionId)
      if (previous && ((previous.invitationId && previous.invitationId !== evidence.invitationId) || previous.requestId !== requestId || previous.kind !== kind || previous.value !== value))
        throw new AuthError('idempotency_conflict', 409)
      const account = await this.repository.find(kind, value)
      if (account && account.status !== 'pending_invitation')
        throw new AuthError('sign_in_required', 409)
      const terms = await this.acceptedTerms(acceptance)
      const record: InvitationRegistration = previous ?? { requestId, accountId: account?.id ?? this.crypto.token(), kind, value, expiresAt }
      record.invitationId = evidence.invitationId
      // Another invitation for this contact may have reserved its subject during enrollment.
      if (account)
        record.accountId = account.id
      if (record.prepared && account && (!requiresMfa || record.secondAt)) {
        record.terms = terms
        await this.repository.saveInvitationRegistration(redemptionId, record)
        return { state: 'prepared', accountId: account.id }
      }
      record.terms = terms
      if (requiresMfa) {
        record.enrollmentSecret ??= await this.crypto.encrypt(this.crypto.newSecret())
        await this.repository.saveInvitationRegistration(redemptionId, record)
        const secret = await this.crypto.decrypt(record.enrollmentSecret)
        if (!authenticatorCode)
          return { state: 'enrollment_required', secret }
        const step = await this.crypto.verifyTotp(secret, authenticatorCode, this.now())
        if (step === null)
          throw new AuthError('invalid_code')
        const recovery = Array.from({ length: 10 }, () => this.crypto.token())
        record.recoveryCodes = await this.crypto.encrypt(JSON.stringify(recovery))
        record.secondAt = this.now()
        record.enrollmentStep = step
      }
      if (!account) {
        await this.createInvitedAccount(record)
      }
      record.prepared = true
      await this.repository.saveInvitationRegistration(redemptionId, record)
      return { state: 'prepared', accountId: record.accountId }
    })
  }

  private async createInvitedAccount(record: InvitationRegistration) {
    await this.repository.save({ id: record.accountId, status: 'pending_invitation', name: '', createdAt: this.now(), securityVersion: 0, identifiers: [{ id: this.crypto.token(), kind: record.kind, value: record.value, verifiedAt: this.now(), recoveryEligible: true, messagingPrimary: true }] })
  }

  /** Called only after School committed acceptance for this same prepared subject. */
  async invitationRecoveryCodesForSession(redemptionId: string, requestId: string, session: AuthSession): Promise<string[] | undefined> {
    const record = await this.repository.invitationRegistration(redemptionId)
    if (!record?.recoveryCodes || !record.credential || record.expiresAt <= this.now() || record.requestId !== requestId || record.accountId !== session.accountId)
      return undefined
    const credential = await this.crypto.decrypt(record.credential)
    if (await this.crypto.digest(credential) !== session.digest)
      return undefined
    return JSON.parse(await this.crypto.decrypt(record.recoveryCodes))
  }

  async finishInvitation(evidence: Pick<InvitationEvidence, 'invitationId' | 'redemptionId' | 'requestId'>, acceptedSubjectId: string): Promise<InvitationSession> {
    const { invitationId, redemptionId, requestId } = evidence
    return this.atomic(async () => {
      const record = await this.repository.invitationRegistration(redemptionId)
      if (!record?.prepared || (record.invitationId !== undefined && record.invitationId !== invitationId) || record.requestId !== requestId || record.accountId !== acceptedSubjectId || record.expiresAt <= this.now())
        throw new AuthError('invalid_invitation', 403)
      const account = await this.repository.find(record.kind, record.value)
      if (account?.id !== acceptedSubjectId || account.status === 'disabled')
        throw new AuthError('sign_in_required', 409)
      if (!record.secondAt && (await this.policy.requiresTotp(account.id) || (await this.repository.security(account.id)).secret))
        throw new AuthError('sign_in_required', 409)
      const recoveryCodes: string[] | undefined = record.recoveryCodes ? JSON.parse(await this.crypto.decrypt(record.recoveryCodes)) : undefined
      if (record.credential) {
        const credential = await this.crypto.decrypt(record.credential)
        const { session } = await this.getSession(credential)
        return { credential, account, session, recoveryCodes }
      }
      if (account.status !== 'pending_invitation')
        throw new AuthError('sign_in_required', 409)
      if (record.enrollmentSecret && record.enrollmentStep !== undefined && recoveryCodes) {
        await this.repository.saveSecurity(account.id, { secret: record.enrollmentSecret, lastStep: record.enrollmentStep, recoveryHashes: await Promise.all(recoveryCodes.map(code => this.crypto.digest(code))) })
      }
      account.status = 'active'
      await this.repository.save(account)
      await this.repository.audit(account.id, 'invitation_contact_verified', this.now())
      const result = await this.complete(account, this.now(), record.kind, record.secondAt, record.terms)
      record.credential = await this.crypto.encrypt(result.credential)
      await this.repository.saveInvitationRegistration(redemptionId, record)
      return { ...result, recoveryCodes }
    })
  }

  async getTerms(locale: TermsLocale) {
    return this.terms?.current(locale) ?? { enforced: false, document: null }
  }

  private async acceptedTerms(input?: TermsAcceptanceInput): Promise<AcceptedTerms | undefined> {
    const policy = await this.getTerms(input?.locale ?? 'fr')
    if (!policy.enforced)
      return undefined
    if (!policy.document)
      throw new AuthError('terms_unavailable', 503)
    if (!input?.accepted)
      throw new AuthError('terms_acceptance_required')
    if (input.version !== policy.document.version)
      throw new AuthError('terms_version_changed', 409)
    return { version: input.version, locale: policy.document.locale, documentHash: policy.document.documentHash }
  }

  async begin(input: {
    termsAcceptance?: TermsAcceptanceInput
    kind: IdentifierKind
    value: string
    channel?: OtpChannel | 'telegram'
    ip: string
    locale?: 'fr' | 'en'
    requestId?: string
    credential?: string
    recoveryEligible?: boolean
  }) {
    const terms = input.credential ? undefined : await this.acceptedTerms(input.termsAcceptance)
    return this.beginAccepted(input, terms)
  }

  private async beginAccepted(input: Parameters<AccountService['begin']>[0], terms?: AcceptedTerms) {
    const value = normalizeIdentifier(input.kind, input.value)
    if (input.channel === 'telegram')
      throw new AuthError('unsupported_channel')
    if (input.kind === 'phone') {
      if (input.channel && input.channel !== 'whatsapp' && input.channel !== 'sms')
        throw new AuthError('unsupported_channel')
      return this.requestPhone({ ...input, channel: input.channel, value, terms })
    }
    if (input.channel && input.channel !== 'email')
      throw new AuthError('invalid_channel')
    const prepared = await this.atomic(async () => {
      const now = this.now()
      const session = input.credential ? await this.requireRecent(input.credential) : null
      const fingerprint = await this.crypto.digest(JSON.stringify(['email', value, session?.digest ?? null, input.recoveryEligible === true, input.locale ?? 'fr', null, terms]))
      if (input.requestId) {
        const replay = await this.repository.deliveryRequest(input.requestId)
        if (replay) {
          if (replay.fingerprint !== fingerprint)
            throw new AuthError('idempotency_conflict', 409)
          const challenge = await this.repository.challenge(replay.challenge)
          if (!challenge)
            throw new AuthError('challenge_expired')
          return { challenge }
        }
      }
      if (!this.emailEnabled)
        throw new AuthError('method_unavailable', 409)
      if (!await this.repository.quota(`send:ip:${input.ip}`, this.localFixtures ? 10000 : 20, 600, now)
        || !await this.repository.quota(`send:recipient:${input.kind}:${value}`, this.localFixtures ? 10000 : 5, 3600, now)
        || !await this.repository.quota(`cooldown:${input.kind}:${value}`, this.localFixtures ? 10000 : 1, 60, now)) {
        throw new AuthError('rate_limited', 429)
      }
      const attempts = await this.repository.supersede(input.kind, value, now)
      if (attempts >= 5)
        throw new AuthError('attempts_exhausted', 429)
      const id = this.crypto.token()
      const challenge: AuthChallenge = { delivery: 'pending', locale: input.locale, terms, id, kind: input.kind, value, channel: 'email' as const, purpose: session ? 'link' as const : 'login' as const, ...(session ? { accountId: session.accountId, sessionDigest: session.digest } : {}), createdAt: now, expiresAt: now + FIVE_MINUTES, attempts, consumed: false, recoveryEligible: input.recoveryEligible === true }
      await this.repository.saveChallenge(challenge)
      if (input.requestId)
        await this.repository.saveDeliveryRequest(input.requestId, fingerprint, id, challenge.expiresAt + 3600000)
      const submit = this.provider.prepareEmailOtp
        ? await this.provider.prepareEmailOtp({ value, attemptId: id, locale: input.locale })
        : () => this.provider.sendOtp({ kind: 'email', channel: 'email', value, attemptId: id })
      return { challenge, submit }
    })
    if (!prepared.submit) {
      if (prepared.challenge.delivery === 'failed')
        throw new AuthError('delivery_unavailable', 503, { serverNow: this.now(), nextResendAt: prepared.challenge.createdAt + 60000 })
      return { ...this.primaryStatus(prepared.challenge), resendAfter: 60 }
    }
    const result = await prepared.submit().catch(() => ({ status: 'failed' as const }))
    return this.atomic(async () => {
      const challenge = (await this.repository.challenge(prepared.challenge.id))!
      challenge.delivery = result?.status ?? 'accepted'
      if (result && 'messageId' in result)
        challenge.messageId = result.messageId
      if (challenge.delivery === 'failed')
        challenge.consumed = true
      await this.repository.saveChallenge(challenge)
      if (challenge.delivery === 'failed')
        throw new AuthError('delivery_unavailable', 503, { serverNow: this.now(), nextResendAt: challenge.createdAt + 60000 })
      return { ...this.primaryStatus(challenge), resendAfter: 60 }
    })
  }

  private phoneMethods(value: string): readonly ('sms' | 'whatsapp')[] {
    if (!this.phone || this.phone.mode === 'disabled' || !this.phone.supports(value))
      return []
    return this.phone.methods?.(value) ?? (this.phone.mode === 'sms_only' ? ['sms'] : ['whatsapp', 'sms'])
  }

  private primaryStatus(challenge: AuthChallenge) {
    const now = this.now()
    const lifecycle = challenge.superseded ? 'superseded' : challenge.consumed ? 'completed' : challenge.attempts >= 5 ? 'exhausted' : challenge.expiresAt <= now ? 'expired' : 'pending'
    const replaceable = !challenge.consumed && !challenge.superseded && challenge.attempts < 5 && now < challenge.expiresAt + 3600000
    const available: readonly OtpChannel[] = challenge.kind === 'phone' ? this.phoneMethods(challenge.value) : this.emailEnabled ? ['email'] : []
    const alternatives = replaceable ? available.filter(method => method !== challenge.channel) : []
    return { state: 'primary_required' as const, challenge: challenge.id, lifecycle, channel: challenge.channel, delivery: challenge.delivery === 'pending' && now - challenge.createdAt > 10000 ? 'uncertain' : challenge.delivery ?? 'accepted', expiresAt: challenge.expiresAt, nextResendAt: challenge.nextResendAt ?? challenge.createdAt + 60000, serverNow: now, alternatives, actions: { resend: replaceable && available.includes(challenge.channel), sms: alternatives.includes('sms') } }
  }

  private async authorizeChallenge(challenge: AuthChallenge, credential?: string) {
    if (challenge.purpose === 'link') {
      const session = await this.requireRecent(credential ?? '')
      if (session.digest !== challenge.sessionDigest || session.accountId !== challenge.accountId)
        throw new AuthError('invalid_challenge', 403)
    }
  }

  async status(challengeId: string, credential?: string) {
    const challenge = await this.repository.challenge(challengeId)
    if (!challenge || this.now() >= challenge.expiresAt + 3600000)
      throw new AuthError('challenge_expired')
    await this.authorizeChallenge(challenge, credential)
    const result = this.primaryStatus(challenge)
    if (challenge.kind === 'phone') {
      const cooldown = await this.repository.cooldown(challenge.value)
      if (cooldown)
        result.nextResendAt = Math.max(result.nextResendAt, cooldown.nextResendAt)
    }
    return result
  }

  async resend(input: { challenge: string, action: 'resend' | 'sms' | 'whatsapp', ip: string, requestId: string, credential?: string }) {
    const previous = await this.repository.challenge(input.challenge)
    if (!previous)
      throw new AuthError('challenge_expired')
    if (previous.kind === 'phone')
      return this.requestPhone(input)
    await this.authorizeChallenge(previous, input.credential)
    if (input.action !== 'resend' || previous.consumed || previous.attempts >= 5 || this.now() >= previous.expiresAt + 3600000)
      throw new AuthError('challenge_expired')
    return this.beginAccepted({ kind: 'email', value: previous.value, channel: 'email', requestId: input.requestId, locale: previous.locale, ip: input.ip, credential: previous.purpose === 'link' ? input.credential : undefined, recoveryEligible: previous.recoveryEligible }, previous.terms)
  }

  private async requestPhone(input: { terms?: AcceptedTerms, value?: string, challenge?: string, channel?: 'sms' | 'whatsapp', action?: 'resend' | 'sms' | 'whatsapp', ip: string, requestId?: string, credential?: string, recoveryEligible?: boolean, locale?: 'fr' | 'en' }) {
    const phone = this.phone
    if (!phone || !this.provider.preparePhoneOtp)
      throw new AuthError('phone_auth_unavailable', 503)
    const requestId = input.requestId ?? this.crypto.token()
    const prepared = await this.atomic(async () => {
      const now = this.now()
      const previous = input.challenge ? await this.repository.challenge(input.challenge) : null
      if (input.challenge && (!previous || previous.kind !== 'phone'))
        throw new AuthError('invalid_challenge')
      const value = previous?.value ?? normalizeIdentifier('phone', input.value ?? '')
      const session = previous?.purpose === 'login' ? null : input.credential ? await this.requireRecent(input.credential) : null
      if (previous)
        await this.authorizeChallenge(previous, input.credential)
      const replay = await this.repository.deliveryRequest(requestId)
      const saved = replay ? await this.repository.challenge(replay.challenge) : null
      const explicit = input.action && input.action !== 'resend' ? input.action : input.channel
      const selected = explicit ?? previous?.channel ?? saved?.channel ?? this.phoneMethods(value)[0] ?? 'whatsapp'
      const fingerprint = await this.crypto.digest(JSON.stringify([value, previous?.id ?? null, input.action ?? 'start', session?.digest ?? null, selected, previous?.recoveryEligible ?? input.recoveryEligible === true, previous?.locale ?? input.locale ?? 'fr', previous?.terms ?? input.terms]))
      if (replay) {
        if (replay.fingerprint !== fingerprint)
          throw new AuthError('idempotency_conflict', 409)
        const challenge = await this.repository.challenge(replay.challenge)
        if (!challenge)
          throw new AuthError('challenge_expired')
        return { challenge }
      }
      if (previous && (previous.consumed || previous.attempts >= 5 || now >= previous.expiresAt + 3600000))
        throw new AuthError(previous.attempts >= 5 ? 'attempts_exhausted' : 'challenge_expired')
      if (phone.mode === 'disabled')
        throw new AuthError('phone_auth_unavailable', 503)
      if (!value.startsWith('+225'))
        throw new AuthError('phone_country_unsupported')
      if (!/^\+225(?:01|05|07)\d{8}$/.test(value))
        throw new AuthError('invalid_identifier')
      if (!phone.supports(value))
        throw new AuthError('phone_country_unsupported')
      if (selected === 'email' || !this.phoneMethods(value).includes(selected))
        throw new AuthError('method_unavailable', 409)
      if (input.action && input.action !== 'resend' && previous?.channel === input.action)
        throw new AuthError('unsupported_channel')
      const cooldown = await this.repository.cooldown(value)
      if (cooldown && now < cooldown.nextResendAt)
        throw new AuthError('rate_limited', 429, { nextResendAt: cooldown.nextResendAt, serverNow: now })
      if (await this.repository.challengeAttempts('phone', value, now) >= 5)
        throw new AuthError('attempts_exhausted', 429)
      if (!await this.repository.reserveSendQuota(input.ip, value, now, this.localFixtures))
        throw new AuthError('rate_limited', 429)
      const attempts = await this.repository.supersede('phone', value, now)
      const count = cooldown && now - cooldown.lastSentAt < 3600000 ? cooldown.count + 1 : 1
      const nextResendAt = now + (count === 1 ? 60 : count === 2 ? 120 : 300) * 1000
      const challenge: AuthChallenge = { terms: previous ? previous.terms : input.terms, id: this.crypto.token(), kind: 'phone', value, channel: selected, purpose: previous?.purpose ?? (session ? 'link' : 'login'), ...(session ? { accountId: session.accountId, sessionDigest: session.digest } : {}), createdAt: now, expiresAt: now + FIVE_MINUTES, attempts, consumed: false, recoveryEligible: previous?.recoveryEligible ?? input.recoveryEligible === true, locale: previous?.locale ?? input.locale ?? 'fr', nextResendAt, delivery: 'pending' }
      // The provider stores only the hash; the plaintext lives in this request.
      const code = await this.provider.preparePhoneOtp!(value)
      await this.repository.saveChallenge(challenge)
      await this.repository.saveCooldown(value, { count, lastSentAt: now, nextResendAt })
      await this.repository.saveDeliveryRequest(requestId, fingerprint, challenge.id, challenge.expiresAt + 3600000)
      return { challenge, code }
    })
    if (!prepared.code)
      return this.primaryStatus(prepared.challenge)
    let result
    try {
      result = await phone.delivery.send({ channel: prepared.challenge.channel, destination: prepared.challenge.value, code: prepared.code, locale: prepared.challenge.locale, attemptId: prepared.challenge.id }) ?? { status: 'accepted' as const }
    }
    catch {
      result = { status: 'uncertain' as const }
    }
    // Network IO never holds the authentication transaction open.
    return this.atomic(async () => {
      const challenge = (await this.repository.challenge(prepared.challenge.id))!
      if (challenge.delivery === 'pending')
        challenge.delivery = result.status
      if (result.messageId) {
        challenge.messageId = result.messageId
        for (const receipt of await this.repository.receipts(result.messageId))
          this.applyReceipt(challenge, receipt)
      }
      await this.repository.saveChallenge(challenge)
      return this.primaryStatus(challenge)
    })
  }

  private applyReceipt(challenge: AuthChallenge, receipt: DeliveryReceipt) {
    if (challenge.channel !== 'whatsapp' || challenge.value !== receipt.destination || (challenge.messageId && challenge.messageId !== receipt.messageId) || (receipt.attemptId && receipt.attemptId !== challenge.id))
      return
    const rank = { pending: 0, uncertain: 0, accepted: 1, failed: 1, sent: 2, delivered: 3, read: 4 }
    const current = challenge.delivery ?? 'pending'
    if (receipt.status === 'failed' ? rank[current] < 3 : rank[receipt.status] > rank[current] && !(current === 'failed' && receipt.status === 'sent'))
      challenge.delivery = receipt.status
    challenge.messageId = receipt.messageId
  }

  async recordReceipt(receipt: DeliveryReceipt) {
    return this.atomic(async () => {
      if (!await this.repository.saveReceipt(receipt, this.now() + 3600000))
        return
      const challenge = receipt.attemptId ? await this.repository.challenge(receipt.attemptId) : await this.repository.challengeByMessage(receipt.messageId)
      if (!challenge || this.now() >= challenge.expiresAt + 3600000)
        return
      this.applyReceipt(challenge, receipt)
      await this.repository.saveChallenge(challenge)
    })
  }

  async verify(challengeId: string, code: string, credential?: string): Promise<AuthOutcome | RegistrationOffer | {
    state: 'linked'
    account: Account
  }> {
    return this.atomic(async () => {
      const challenge = await this.repository.challenge(challengeId)
      if (!challenge || challenge.consumed || challenge.expiresAt <= this.now())
        throw new AuthError('challenge_expired')
      if (challenge.attempts >= 5)
        throw new AuthError('attempts_exhausted', 429)
      let linkingSession: AuthSession | null = null
      if (challenge.purpose === 'link') {
        linkingSession = await this.requireRecent(credential ?? '')
        if (linkingSession.digest !== challenge.sessionDigest || linkingSession.accountId !== challenge.accountId)
          throw new AuthError('invalid_challenge', 403)
      }
      challenge.attempts++
      await this.repository.saveChallenge(challenge)
      if (!/^\d{6}$/.test(code))
        throw new AuthError('invalid_code')
      const evidence = await this.provider.verifyOtp({ kind: challenge.kind, value: challenge.value, code })
      if (!evidence || evidence.kind !== challenge.kind || evidence.value !== challenge.value)
        throw new AuthError('invalid_code')
      // A proven identifier starts a new attempt budget. Resends without proof
      // still inherit failures from superseded challenges.
      await this.repository.resetChallengeAttempts(challenge.kind, challenge.value)
      challenge.attempts = 0
      challenge.consumed = true
      await this.repository.saveChallenge(challenge)
      let account = await this.repository.find(challenge.kind, challenge.value)
      if (linkingSession) {
        if (account && account.id !== linkingSession.accountId)
          throw new AuthError('identifier_unavailable', 409)
        account = await this.repository.get(linkingSession.accountId)
        if (!account || account.status !== 'active')
          throw new AuthError('account_disabled', 403)
        if (!account.identifiers.some(i => i.kind === challenge.kind && i.value === challenge.value)) {
          account.identifiers.push({ id: this.crypto.token(), kind: challenge.kind, value: challenge.value, verifiedAt: this.now(), recoveryEligible: challenge.recoveryEligible })
          await this.repository.save(account)
        }
        await this.repository.linkProvider(evidence, account.id)
        await this.repository.audit(account.id, 'identifier_linked', this.now())
        return { state: 'linked' as const, account }
      }
      if (challenge.kind === 'email' && (!account || account.status === 'pending_invitation')) {
        const proof = this.crypto.token()
        const expiresAt = this.now() + FIVE_MINUTES
        const { eligible } = await this.registrationPolicy()
        challenge.registration = { digest: await this.crypto.digest(proof), expiresAt, evidence, consumed: false }
        await this.repository.saveChallenge(challenge)
        return { state: 'registration_required' as const, challenge: challenge.id, proof, expiresAt, eligible }
      }
      return this.finishPrimary(challenge, evidence, account)
    })
  }

  async completeRegistration(input: { challenge: string, proof: string, termsAcceptance?: TermsAcceptanceInput }): Promise<AuthOutcome> {
    return this.atomic(async () => {
      const challenge = await this.repository.challenge(input.challenge)
      const registration = challenge?.registration
      if (!challenge || challenge.kind !== 'email' || challenge.purpose !== 'login' || challenge.superseded
        || !registration || registration.consumed || registration.expiresAt <= this.now()
        || registration.evidence.provider !== this.provider.generation || registration.digest !== await this.crypto.digest(input.proof)) {
        throw new AuthError('registration_expired', 401)
      }

      const terms = await this.acceptedTerms(input.termsAcceptance)
      const account = await this.repository.find('email', challenge.value)
      if ((!account || account.status === 'pending_invitation') && !(await this.registrationPolicy()).eligible)
        throw new AuthError('registration_unavailable', 403)

      registration.consumed = true
      challenge.terms = terms
      await this.repository.saveChallenge(challenge)
      return this.finishPrimary(challenge, registration.evidence, account)
    })
  }

  async teacherSignIn(code: string, ip: string, acceptance?: TermsAcceptanceInput): Promise<AuthOutcome> {
    return this.atomic(async () => {
      if (!await this.repository.quota(`teacher-code:ip:${ip}`, 20, 600, this.now()))
        throw new AuthError('rate_limited', 429)
      const target = await this.teacherCodes?.lookup(code)
      if (!target || !await this.teacherCodes!.eligible(target, target.accountId))
        throw new AuthError('invalid_code', 401)
      const account = await this.repository.get(target.accountId)
      if (account?.status !== 'active')
        throw new AuthError('invalid_code', 401)
      const terms = await this.acceptedTerms(acceptance)
      const teacherScope = { schoolId: target.schoolId, teacherId: target.teacherId }
      if ((await this.repository.security(account.id)).secret) {
        const token = this.crypto.token()
        await this.repository.savePending({ digest: await this.crypto.digest(token), accountId: account.id, primaryAt: this.now(), method: 'teacher_code', teacherScope, expiresAt: this.now() + FIVE_MINUTES, attempts: 0, generation: this.provider.generation, securityVersion: account.securityVersion, recoveryEligible: false, terms })
        return { state: 'totp_required', challenge: token }
      }
      if (await this.policy.requiresTotp(account.id))
        throw new AuthError('use_standard_login_for_enrollment', 403)
      return this.complete(account, this.now(), 'teacher_code', undefined, terms, teacherScope)
    })
  }

  private async finishPrimary(challenge: AuthChallenge, evidence: PrimaryEvidence, account: Account | null): Promise<AuthOutcome> {
    const existingMapping = await this.repository.mappedAccount(evidence)
    if (!account && existingMapping)
      throw new AuthError('continuity_proof_required', 403)
    if (!account) {
      account = { id: this.crypto.token(), status: 'active', name: '', securityVersion: 0, createdAt: this.now(), identifiers: [{ id: this.crypto.token(), kind: challenge.kind, value: challenge.value, verifiedAt: this.now(), recoveryEligible: true }] }
      await this.repository.save(account)
      await this.repository.audit(account.id, 'account_created', this.now())
    }
    // A verified ordinary registration can win the race with School activation.
    // Reuse the subject so a School commit in flight still names the contact owner.
    if (account.status === 'pending_invitation') {
      if (existingMapping && existingMapping !== account.id)
        throw new AuthError('continuity_proof_required', 403)
      account.status = 'active'
      await this.repository.save(account)
      await this.repository.audit(account.id, 'account_created', this.now())
    }
    if (account.status !== 'active')
      throw new AuthError('account_disabled', 403)
    const identifier = account.identifiers.find(i => i.kind === challenge.kind && i.value === challenge.value)!
    if ((existingMapping && existingMapping !== account.id) || (!existingMapping && !identifier.recoveryEligible))
      throw new AuthError('continuity_proof_required', 403)
    await this.repository.linkProvider(evidence, account.id)
    const security = await this.repository.security(account.id)
    if (security.secret || await this.policy.requiresTotp(account.id)) {
      const token = this.crypto.token()
      await this.repository.savePending({ digest: await this.crypto.digest(token), accountId: account.id, primaryAt: this.now(), method: challenge.kind, expiresAt: this.now() + FIVE_MINUTES, attempts: 0, generation: this.provider.generation, securityVersion: account.securityVersion, recoveryEligible: identifier.recoveryEligible, terms: challenge.terms })
      return { state: security.secret ? 'totp_required' as const : 'enrollment_required' as const, challenge: token }
    }
    return this.complete(account, this.now(), challenge.kind, undefined, challenge.terms)
  }

  private async complete(account: Account, primaryAt: number, method: AuthSession['method'], secondAt?: number, terms?: AcceptedTerms, teacherScope?: TeacherScope): Promise<Extract<AuthOutcome, { state: 'complete' }>> {
    const credential = this.crypto.token()
    const session: AuthSession = { id: this.crypto.token(), accountId: account.id, digest: await this.crypto.digest(credential), primaryAt, teacherScope, ...(secondAt === undefined ? {} : { secondAt }), method, expiresAt: this.now() + 7 * 86400000, securityVersion: account.securityVersion, generation: this.provider.generation }
    if (terms)
      await this.repository.saveTermsAcceptance({ ...terms, accountId: account.id, acceptedAt: this.now() })
    await this.repository.saveSession(session)
    await this.repository.audit(account.id, 'authentication_completed', this.now())
    return { state: 'complete', credential, account, session }
  }

  private async requirePending(token: string): Promise<{
    pending: PendingAuth
    account: Account
  }> {
    const pending = await this.repository.pending(await this.crypto.digest(token))
    if (!pending || pending.expiresAt <= this.now() || pending.generation !== this.provider.generation)
      throw new AuthError('challenge_expired', 401)
    const account = await this.repository.get(pending.accountId)
    if (!account || account.status !== 'active' || account.securityVersion !== pending.securityVersion)
      throw new AuthError('reauthentication_required', 401)
    if (pending.teacherScope && !await this.teacherCodes?.eligible(pending.teacherScope, account.id))
      throw new AuthError('reauthentication_required', 401)
    if (pending.attempts >= 5)
      throw new AuthError('attempts_exhausted', 429)
    return { pending, account }
  }

  async verifySecondFactor(token: string, code: string): Promise<AuthOutcome> {
    return this.atomic(async () => {
      const { pending, account } = await this.requirePending(token)
      pending.attempts++
      await this.repository.savePending(pending)
      const security = await this.repository.security(account.id)
      if (!security.secret || pending.replacing)
        throw new AuthError('enrollment_required')
      const step = await this.crypto.verifyTotp(await this.crypto.decrypt(security.secret), code, this.now(), security.lastStep)
      if (step === null)
        throw new AuthError('invalid_code')
      security.lastStep = step
      await this.repository.saveSecurity(account.id, security)
      await this.repository.deletePending(pending.digest)
      return this.complete(account, pending.primaryAt, pending.method, this.now(), pending.terms, pending.teacherScope)
    })
  }

  async beginEnrollment(input: {
    credential?: string
    challenge?: string
  }) {
    return this.atomic(async () => {
      let token = input.challenge
      let pending: PendingAuth
      if (token) {
        ({ pending } = await this.requirePending(token))
      }
      else {
        const session = await this.requireRecent(input.credential ?? '')
        token = this.crypto.token()
        pending = { digest: await this.crypto.digest(token), accountId: session.accountId, primaryAt: session.primaryAt, method: session.method, expiresAt: this.now() + FIVE_MINUTES, attempts: 0, generation: this.provider.generation, securityVersion: session.securityVersion, recoveryEligible: false }
      }
      if (pending.teacherScope)
        throw new AuthError('use_standard_login_for_enrollment', 403)
      if ((await this.repository.security(pending.accountId)).secret && !pending.replacing)
        throw new AuthError('totp_already_enabled', 409)
      if (!pending.enrollmentSecret)
        pending.enrollmentSecret = await this.crypto.encrypt(this.crypto.newSecret())
      await this.repository.savePending(pending)
      const secret = await this.crypto.decrypt(pending.enrollmentSecret)
      return { state: 'enrollment_required' as const, challenge: token, secret, uri: `otpauth://totp/EDAYA:${encodeURIComponent(pending.accountId)}?secret=${secret}&issuer=EDAYA&algorithm=SHA1&digits=6&period=30` }
    })
  }

  async confirmEnrollment(token: string, code: string) {
    return this.atomic(async () => {
      const { pending, account } = await this.requirePending(token)
      if (!pending.enrollmentSecret)
        throw new AuthError('enrollment_required')
      pending.attempts++
      await this.repository.savePending(pending)
      const existing = await this.repository.security(account.id)
      if (existing.secret && !pending.replacing)
        throw new AuthError('totp_already_enabled', 409)
      const step = await this.crypto.verifyTotp(await this.crypto.decrypt(pending.enrollmentSecret), code, this.now())
      if (step === null)
        throw new AuthError('invalid_code')
      const recoveryCodes = Array.from({ length: 10 }, () => this.crypto.token())
      await this.repository.saveSecurity(account.id, { secret: pending.enrollmentSecret, lastStep: step, recoveryHashes: await Promise.all(recoveryCodes.map(c => this.crypto.digest(c))) })
      account.securityVersion++
      await this.repository.save(account)
      await this.repository.revoke(account.id)
      await this.repository.deletePending(pending.digest)
      await this.repository.audit(account.id, 'totp_enrolled', this.now())
      return { ...await this.complete(account, pending.primaryAt, pending.method, this.now(), pending.terms, pending.teacherScope), recoveryCodes }
    })
  }

  async recover(token: string, recoveryCode: string) {
    return this.atomic(async () => {
      const { pending, account } = await this.requirePending(token)
      pending.attempts++
      await this.repository.savePending(pending)
      if (!pending.recoveryEligible || pending.replacing)
        throw new AuthError('recovery_unavailable', 403)
      const security = await this.repository.security(account.id)
      const digest = await this.crypto.digest(recoveryCode)
      if (!security.secret || !security.recoveryHashes.includes(digest))
        throw new AuthError('invalid_code')
      security.recoveryHashes = security.recoveryHashes.filter(h => h !== digest)
      await this.repository.saveSecurity(account.id, security)
      account.securityVersion++
      await this.repository.save(account)
      await this.repository.revoke(account.id)
      await this.repository.deletePending(pending.digest)
      const next = this.crypto.token()
      await this.repository.savePending({ ...pending, digest: await this.crypto.digest(next), replacing: true, attempts: 0, securityVersion: account.securityVersion, expiresAt: this.now() + FIVE_MINUTES })
      await this.repository.audit(account.id, 'recovery_started', this.now())
      return { state: 'enrollment_required' as const, challenge: next }
    })
  }

  async getSession(credential: string): Promise<{
    account: Account
    session: AuthSession
  }> {
    const session = credential ? await this.repository.session(await this.crypto.digest(credential)) : null
    if (!session || session.expiresAt <= this.now() || session.generation !== this.provider.generation)
      throw new AuthError('reauthentication_required', 401)
    const account = await this.repository.get(session.accountId)
    if (!account || account.status !== 'active' || account.securityVersion !== session.securityVersion)
      throw new AuthError('reauthentication_required', 401)
    if (session.teacherScope && !await this.teacherCodes?.eligible(session.teacherScope, account.id))
      throw new AuthError('reauthentication_required', 401)
    if (!session.secondAt && ((await this.repository.security(account.id)).secret || await this.policy.requiresTotp(account.id)))
      throw new AuthError('reauthentication_required', 401)
    return { account, session }
  }

  private async requireRecent(credential: string) {
    const { session } = await this.getSession(credential)
    if (session.teacherScope || this.now() - session.primaryAt > FIVE_MINUTES || (session.secondAt && this.now() - session.secondAt > FIVE_MINUTES))
      throw new AuthError('reauthentication_required', 401)
    return session
  }

  async selectMessagingPrimary(credential: string, identifierId: string) {
    await this.atomic(async () => {
      const session = await this.requireRecent(credential)
      const account = (await this.repository.get(session.accountId))!
      const target = account.identifiers.find(identifier => identifier.id === identifierId)
      if (!target)
        throw new AuthError('identifier_not_found', 404)
      for (const identifier of account.identifiers) {
        if (identifier.kind === target.kind)
          identifier.messagingPrimary = identifier.id === target.id
      }
      await this.repository.save(account)
    })
  }

  async unlink(credential: string, identifierId: string) {
    return this.atomic(async () => {
      const session = await this.requireRecent(credential)
      const account = (await this.repository.get(session.accountId))!
      const identifier = account.identifiers.find(i => i.id === identifierId)
      if (!identifier)
        throw new AuthError('identifier_not_found', 404)
      const remaining = account.identifiers.filter(i => i.id !== identifierId)
      if (!remaining.some(i => i.recoveryEligible))
        throw new AuthError('recovery_identifier_required')
      account.identifiers = remaining
      account.securityVersion++
      await this.repository.save(account)
      await this.repository.unlinkProvider(identifier.kind, identifier.value)
      await this.repository.revoke(account.id)
      await this.repository.audit(account.id, 'identifier_unlinked', this.now())
    })
  }

  async securityStatus(credential: string) {
    const { account } = await this.getSession(credential)
    return { totpEnabled: !!(await this.repository.security(account.id)).secret, totpRequired: await this.policy.requiresTotp(account.id) }
  }

  async disableTotp(credential: string) {
    return this.atomic(async () => {
      const session = await this.requireRecent(credential)
      if (await this.policy.requiresTotp(session.accountId))
        throw new AuthError('totp_required', 403)
      const account = (await this.repository.get(session.accountId))!
      await this.repository.saveSecurity(account.id, { recoveryHashes: [] })
      account.securityVersion++
      await this.repository.save(account)
      await this.repository.revoke(account.id)
      await this.repository.audit(account.id, 'totp_disabled', this.now())
    })
  }

  async signOut(credential: string, all = false) {
    return this.atomic(async () => {
      const session = all ? await this.requireRecent(credential) : (await this.getSession(credential)).session
      await this.repository.revoke(session.accountId, all ? undefined : session.digest)
    })
  }
}
