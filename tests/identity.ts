import type { teacherPolicy } from '../bindings/teacher-codes'
import { claimIdentity } from '../bindings/claims'
import { accountBinding, languageSync } from '../bindings/accounts'
import assert from 'node:assert/strict'
import { totpCode } from '../../edaya_backend/package/adaptor-account/src/security'
import { randomBytes } from 'node:crypto'
import { createAuthClient } from '../../edaya_frontend/.generated/api-client/src/index'
import { createAccountTransport } from '../../edaya_frontend/packages/web-auth/src/transport'
import { createAccessTokenManager } from '../../edaya_frontend/packages/web-auth/src/access-token'
import { createIdentityApp } from '../../edaya_backend/apps/api/src/identity/app'
import { parseEnv } from '../../edaya_backend/apps/api/src/identity/env'
import {
  attachIdentityRuntime,
  createIdentityRuntime,
} from '../../edaya_backend/apps/api/src/identity/runtime'

// Only the issuer from the baseline runs here. Deliveries and storage stay in memory.
export async function issuedCredentials(issuer: string) {
  const origin = 'https://staff.test'
  const email = 'test-user@example.com'
  const delivered = new Map<string, string>()
  const env = parseEnv(
    {
      ALLOW_PUBLIC_ACCOUNT_REGISTRATION: true,
      NODE_ENV: 'test',
      LOG_LEVEL: 'silent',
      AUTH_DATABASE_URL: 'pglite:memory',
      BETTER_AUTH_SECRET: randomBytes(32).toString('hex'),
      BETTER_AUTH_URL: issuer,
      FIRST_PARTY_API_ORIGINS: issuer,
      TRUSTED_ORIGINS: origin,
    },
    'test',
  )
  let policy: ReturnType<typeof teacherPolicy> | undefined
  let projectLanguage: ReturnType<typeof languageSync> | undefined
  let elapsed = 0
  const fixtureNow = () => Date.now() + elapsed
  const runtime = await createIdentityRuntime(env, {
    now: fixtureNow,
    notificationLanguageSync: async (change) => {
      if (!projectLanguage)
        throw new Error('Account projection temporarily unavailable')
      await projectLanguage(change)
    },
    teacherCodesAvailable: async () =>
      policy ? policy.teacherCodesAvailable() : false,
    teacherEligible: async (scope, subject) =>
      policy ? policy.teacherEligible(scope, subject) : false,
    delivery: {
      async send(message) {
        delivered.set(message.destination, message.code)
      },
    },
  })
  try {
    attachIdentityRuntime(env, runtime)
    const app = createIdentityApp()
    let cookie = ''
    const browser = createAuthClient(
      createAccountTransport(issuer, (url, init) => {
        const headers = new Headers(init?.headers)
        headers.set('origin', origin)
        if (cookie) headers.set('cookie', cookie)
        return Promise.resolve(
          app.request(url, { ...init, headers }, env),
        ).then((response) => {
          const next = response.headers.get('set-cookie')
          if (next) cookie = next.split(';')[0]
          return response
        })
      }),
    )
    const login = await browser.startOtp({
      kind: 'email',
      channel: 'email',
      value: email,
    })
    const proof = await browser.verifyOtp({
      challenge: login.challenge,
      code: delivered.get(email)!,
    })
    assert.equal(proof.state, 'registration_required')
    const result = await browser.completeRegistration({
      challenge: login.challenge,
      proof: proof.proof,
    })
    assert.equal(result.state, 'complete')
    assert.ok(cookie)
    assert.equal(result.token, undefined)
    const snapshot = await browser.getSession({})
    assert.equal(snapshot.user.id, result.user.id)
    const tokens = createAccessTokenManager((resource) =>
      browser.accessToken({ resource }),
    )
    const first = await tokens.get(issuer)
    tokens.invalidate(issuer, first)
    const renewed = await tokens.get(issuer)
    const native = async (path: string, body: unknown, credential?: string) => {
      const res = await app.request(
        issuer + '/auth/edaya/' + path,
        {
          method: 'POST',
          headers: {
            'Content-Type': 'application/json',
            'X-Edaya-Client': 'native',
            origin,
            ...(credential ? { Authorization: 'Bearer ' + credential } : {}),
          },
          body: JSON.stringify(body),
        },
        env,
      )
      assert.equal(res.status, 200, path)
      return res.json()
    }
    const targetEmail = 'revoke-me@example.test'
    const check = await native('otp/start', {
      kind: 'email',
      channel: 'email',
      value: targetEmail,
    })
    const targetProof = await native('otp/verify', {
      challenge: check.challenge,
      code: delivered.get(targetEmail),
    })
    const target = await native('registration/complete', {
      challenge: check.challenge,
      proof: targetProof.proof,
    })
    const verifyRevocation = async () => {
      const response = await app.request(
        issuer + '/auth/edaya/session',
        {
          method: 'POST',
          headers: {
            'Content-Type': 'application/json',
            'X-Edaya-Client': 'native',
            origin,
            Authorization: 'Bearer ' + target.token,
          },
          body: '{}',
        },
        env,
      )
      assert.equal(response.status, 401)
    }
    const started = await native('otp/start', {
      kind: 'email',
      channel: 'email',
      value: 'native@example.com',
    })
    const challenge = started.challenge
    const offer = await native('otp/verify', {
      challenge,
      code: delivered.get('native@example.com'),
    })
    const completed = await native('registration/complete', {
      challenge,
      proof: offer.proof,
    })
    assert.ok(completed.token)
    const issued = await native(
      'access-token',
      { resource: issuer },
      completed.token,
    )
    assert.equal(
      (await native('session', {}, completed.token)).user.id,
      completed.user.id,
    )
    const teacherTokens = createAccessTokenManager((resource) =>
      native('access-token', { resource }, completed.token),
    )
    const teacherToken = () => teacherTokens.get(issuer)
    const ownerToken = () => tokens.get(issuer)
    const teacherCodes: string[] = []
    runtime.quickCodeDelivery = {
      supports: (kind) => kind === 'email',
      async send(_channel, destination, code) {
        assert.equal(destination, 'native@example.com')
        teacherCodes.push(code)
        return 'accepted'
      },
    }
    async function handler(req: Request) {
      const url = new URL(req.url)
      const headers = Object.fromEntries(req.headers.entries())
      const body = req.method === 'POST' ? await req.arrayBuffer() : undefined
      return await app.request(
        issuer + url.pathname + url.search,
        { method: req.method, headers, body },
        env,
      )
    }
    async function verifyBinding(baseUrl: string) {
      let sessionCookie = ''
      const account = createAuthClient(
        createAccountTransport(baseUrl, async (url, init) => {
          const headers = new Headers(init?.headers)
          headers.set('origin', origin)
          if (sessionCookie) headers.set('cookie', sessionCookie)
          const response = await fetch(url, { ...init, headers })
          assert.equal(
            response.headers.get('access-control-allow-origin'),
            origin,
          )
          assert.equal(
            response.headers.get('access-control-allow-credentials'),
            'true',
          )
          const next = response.headers.get('set-cookie')
          if (next) sessionCookie = next.split(';')[0]
          return response
        }),
      )
      assert.ok(
        (await account.methods()).methods.some((m) => m.key === 'email_otp'),
      )
      assert.equal(typeof (await account.terms()).enforced, 'boolean')
      const email = 'gateway@example.com'
      const login = await account.startOtp({
        kind: 'email',
        value: email,
        channel: 'email',
      })
      const challenge = login.challenge
      assert.equal(
        (await account.statusOtp({ challenge })).lifecycle,
        'pending',
      )
      const offer = await account.verifyOtp({
        challenge,
        code: delivered.get(email)!,
      })
      assert.equal(offer.state, 'registration_required')
      const result = await account.completeRegistration({
        challenge,
        proof: offer.proof,
      })
      assert.ok(sessionCookie)
      assert.equal(result.token, undefined)
      assert.equal((await account.getSession({})).user.id, result.user.id)
      assert.equal((await account.security({})).totpEnabled, false)
      await account.selectNotificationLanguage({ locale: 'fr' })
      assert.equal((await account.notificationLanguage({})).locale, 'fr')
      const issued = await account.accessToken({ resource: issuer })
      const profiles = await fetch(baseUrl + '/core/authorization/profiles', {
        headers: { Authorization: 'Bearer ' + issued.accessToken },
      })
      assert.deepEqual(await profiles.json(), { profiles: [] })
      const setup = await account.enroll({})
      const confirmed = await account.confirmEnrollment({
        challenge: setup.challenge,
        code: totpCode(setup.secret, Math.floor(Date.now() / 30000)),
      })
      assert.equal(confirmed.state, 'complete')
      assert.equal((await account.security({})).totpEnabled, true)
      assert.ok((await account.getSession({})).session.secondFactorAt)
      assert.equal((await account.signOut({})).success, true)
      await assert.rejects(account.getSession({}), { status: 401 })
      // Advance only the fixture's account clock between one-time challenges.
      async function loginAgain() {
        elapsed += 61000
        const request = await account.startOtp({
          kind: 'email',
          channel: 'email',
          value: email,
        })
        return account.verifyOtp({
          challenge: request.challenge,
          code: delivered.get(email)!,
        })
      }
      try {
        const second = await loginAgain()
        assert.equal(second.state, 'totp_required')
        const loggedIn = await account.verifyTotp({
          challenge: second.challenge,
          code: totpCode(setup.secret, Math.floor(fixtureNow() / 30000)),
        })
        assert.equal(loggedIn.state, 'complete')
        assert.equal(loggedIn.user.id, result.user.id)
        const backup = 'additional@example.com'
        const link = await account.linkIdentifier({
          kind: 'email',
          value: backup,
          channel: 'email',
        })
        elapsed += 61000
        const resent = await account.resendOtp({
          challenge: link.challenge,
          action: 'resend',
          requestId: crypto.randomUUID(),
        })
        const linked = await account.verifyOtp({
          challenge: resent.challenge,
          code: delivered.get(backup)!,
        })
        assert.equal(linked.state, 'linked')
        const identifierId = linked.account.identifiers.find(
          (row) => row.value === backup,
        )?.id
        assert.ok(identifierId)
        assert.ok(
          (await account.selectMessagingPrimary({ identifierId })).success,
        )
        const selected = await account.getSession({})
        assert.equal(
          selected.account.identifiers.find((row) => row.messagingPrimary)?.id,
          identifierId,
        )
        assert.ok((await account.unlinkIdentifier({ identifierId })).success)
        await assert.rejects(account.getSession({}), { status: 401 })
        const pending = await loginAgain()
        assert.equal(pending.state, 'totp_required')
        const recovered = await account.recover({
          challenge: pending.challenge,
          code: confirmed.recoveryCodes[0],
        })
        assert.equal(recovered.state, 'enrollment_required')
        const replacement = await account.enroll({
          challenge: recovered.challenge,
        })
        const session = await account.confirmEnrollment({
          challenge: replacement.challenge,
          code: totpCode(replacement.secret, Math.floor(fixtureNow() / 30000)),
        })
        assert.equal(session.state, 'complete')
        assert.equal(session.account.identifiers.length, 1)
        assert.ok((await account.disableTotp({})).success)
        await assert.rejects(account.getSession({}), { status: 401 })
        const restored = await loginAgain()
        assert.equal(restored.state, 'complete')
        assert.equal((await account.security({})).totpEnabled, false)
        await account.signOut({})
        console.log(
          'PASS identity binding, resend, secondary identifier, messaging primary, TOTP sign-in and recovery',
        )
      } finally {
        elapsed = 0
      }
      const nativeClient = createAuthClient(
        createAccountTransport(baseUrl, (url, init) => {
          const headers = new Headers(init?.headers)
          headers.set('x-edaya-client', 'native')
          headers.set('authorization', 'Bearer ' + completed.token)
          return fetch(url, { ...init, headers })
        }),
      )
      assert.equal(
        (await nativeClient.getSession({})).user.id,
        completed.user.id,
      )
      assert.equal(
        (await nativeClient.accessToken({ resource: issuer })).tokenType,
        'Bearer',
      )
      console.log(
        'PASS bound identity service, OTP registration, browser cookie, native renewal and preferences',
      )
      // The teacher client renews against this session throughout the journeys.
      return async () => {
        assert.equal((await nativeClient.signOutAll({})).success, true)
        await assert.rejects(nativeClient.getSession({}), { status: 401 })
        await assert.rejects(nativeClient.accessToken({ resource: issuer }), {
          status: 401,
        })
        console.log('PASS native sign-out revokes session and renewal')
      }
    }
    async function close() {
      try {
        await browser.signOut({})
        await assert.rejects(browser.accessToken({ resource: issuer }), {
          status: 401,
        })
      } finally {
        await runtime.close()
      }
    }
    return {
      close,
      handler,
      cookie: () => cookie,
      claims: (secret: string, platform: Parameters<typeof claimIdentity>[2]) =>
        claimIdentity(runtime, secret, platform),
      verifyBinding,
      projectLanguageVia(stub: Parameters<typeof languageSync>[0]) {
        projectLanguage = languageSync(stub)
      },
      selectNotificationLanguage: (locale: 'fr' | 'en' | null) =>
        browser.selectNotificationLanguage({ locale }),
      get teacherCode() {
        return teacherCodes.at(-1)
      },
      teacherCodes,
      configureTeacherPolicy(input: ReturnType<typeof teacherPolicy>) {
        policy = input
      },
      guardianCode: () => delivered.get(email),
      accounts: (project: Parameters<typeof accountBinding>[1]) =>
        accountBinding(runtime, project),
      verifyRevocation,
      deliveryCode: (address: string) => delivered.get(address),
      keys: runtime.keys.jwks.keys,
      first,
      renewed,
      teacherToken,
      ownerToken,
      async renew(authorization: string) {
        if (authorization === 'Bearer ' + renewed)
          return 'Bearer ' + (await ownerToken())
        if (authorization === 'Bearer ' + issued.accessToken)
          return 'Bearer ' + (await teacherToken())
        return authorization
      },
      subject: result.user.id,
      native: issued.accessToken,
      nativeSubject: completed.user.id,
    }
  } catch (error) {
    await runtime.close()
    throw error
  }
}
