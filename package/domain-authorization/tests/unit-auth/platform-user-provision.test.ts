import type { AtomicExecutionPort } from '@edaya/core'
import {
  ActorAssuranceLevel,
  AuthorizationError,
  createPlatformActorMetadata,
  createPlatformUser,
  deactivatePlatformUser,
  PLATFORM_BOOTSTRAP_SUBJECT_ID,
  reconcileBootstrapPlatformUser,
} from '@edaya/authorization'
import { ALL_PLATFORM_PERMISSIONS, Permission, PlatformUser } from '@edaya/core'
import { describe, expect, mock, test } from 'bun:test'

const now = new Date('2026-09-01T00:00:00Z')
const atomic = { execute: async <T>(operation: () => Promise<T>) => operation() }

function platformActor() {
  return createPlatformActorMetadata({
    subjectId: 'subject-op',
    actorId: 'platform-op',
    requestId: 'test',
    authenticatedAt: now,
    assuranceLevel: ActorAssuranceLevel.Verified,
    email: 'op@edaya.test',
  })
}

function createPlatformUserRepository() {
  const users: PlatformUser[] = []
  return {
    users,
    repository: {
      findById: mock(async (id: string) => users.find(user => user.id === id)),
      findBySubjectId: mock(async (subjectId: string) => users.find(user => user.subjectId === subjectId)),
      findByEmail: mock(async (email: string) => users.find(user => user.email === email.trim().toLowerCase())),
      list: mock(async () => users),
      save: mock(async (user: PlatformUser) => {
        const index = users.findIndex(entry => entry.id === user.id)
        if (index >= 0) {
          users[index] = user
        }
        else {
          users.push(user)
        }
        return user
      }),
    },
  }
}

describe('platform user provision', () => {
  test.each([false, undefined, null])('never bootstraps with verification %s', async (emailVerified) => {
    const { repository, users } = createPlatformUserRepository()
    const result = await reconcileBootstrapPlatformUser(repository as never, {
      subjectId: 'unverified',
      email: 'op@edaya.test',
      emailVerified: emailVerified as boolean,
    }, atomic)
    expect(result).toBeUndefined()
    expect(users).toHaveLength(0)
    expect(repository.save).not.toHaveBeenCalled()
  })

  test('bootstraps an active operator once and does not resurrect inactive rows', async () => {
    const { repository, users } = createPlatformUserRepository()
    const created = await reconcileBootstrapPlatformUser(repository as never, {
      subjectId: 'sub-1',
      email: 'Op@EDaya.test',
      emailVerified: true,
    }, atomic)

    expect(created?.email).toBe('op@edaya.test')
    expect(created?.createdBySubjectId).toBe(PLATFORM_BOOTSTRAP_SUBJECT_ID)
    expect(created?.permissions).toEqual([...ALL_PLATFORM_PERMISSIONS])
    expect(users).toHaveLength(1)

    const again = await reconcileBootstrapPlatformUser(repository as never, {
      subjectId: 'sub-1',
      email: 'op@edaya.test',
      emailVerified: true,
    }, atomic)
    expect(again?.id).toBe(created?.id)
    expect(users).toHaveLength(1)

    users[0] = new PlatformUser({ ...users[0]!.data, isActive: false })
    const resurrected = await reconcileBootstrapPlatformUser(repository as never, {
      subjectId: 'sub-1',
      email: 'op@edaya.test',
      emailVerified: true,
    }, atomic)
    expect(resurrected).toBeUndefined()
    expect(users[0]?.isActive).toBe(false)
  })

  test('defaults created permissions to a subset of the caller', async () => {
    const { repository, users } = createPlatformUserRepository()
    users.push(new PlatformUser({ id: 'platform-op', subjectId: 'subject-op', email: 'op@edaya.test', permissions: [Permission.PLATFORM_USER_READ, Permission.PLATFORM_USER_MANAGE], isActive: true, createdBySubjectId: 'bootstrap' }))
    const limited = platformActor()
    const created = await createPlatformUser(repository as never, limited, {
      subjectId: 'sub-2',
      email: 'second@edaya.test',
    }, atomic)
    expect(created.permissions).toEqual([
      Permission.PLATFORM_USER_READ,
      Permission.PLATFORM_USER_MANAGE,
    ])
  })

  test('reconciles an existing bootstrap admin once and preserves its identity and creation metadata', async () => {
    const { repository, users } = createPlatformUserRepository()
    const existing = new PlatformUser({ id: 'legacy', subjectId: 'legacy-account', email: 'op@edaya.test', permissions: [Permission.PLATFORM_USER_READ], createdBySubjectId: 'original-creator', isActive: true, revision: 3, createdAt: now, updatedAt: now })
    users.push(existing)
    const input = { subjectId: existing.subjectId, email: existing.email, emailVerified: true }
    const lock = mock((options: unknown) => options)
    const locked: AtomicExecutionPort = { execute(operation, options) {
      lock(options)
      return atomic.execute(operation)
    } }
    const upgraded = await reconcileBootstrapPlatformUser(repository as never, input, locked)
    expect(upgraded?.permissions).toEqual([...ALL_PLATFORM_PERMISSIONS])
    expect(upgraded?.revision).toBe(4)
    expect(upgraded?.id).toBe(existing.id)
    expect(upgraded?.createdAt).toEqual(now)
    expect(upgraded?.createdBySubjectId).toBe('original-creator')
    expect(lock).toHaveBeenCalledWith({ lockKeys: ['platform-users'] })
    expect(await reconcileBootstrapPlatformUser(repository as never, input, locked)).toBe(upgraded)
    expect(repository.save).toHaveBeenCalledTimes(1)
  })

  test('does not upgrade an unverified existing operator or claim another subject’s email', async () => {
    const { repository, users } = createPlatformUserRepository()
    users.push(new PlatformUser({ id: 'legacy', subjectId: 'legacy-account', email: 'op@edaya.test', permissions: [Permission.PLATFORM_USER_READ], createdBySubjectId: 'fixture', isActive: true }))
    expect(await reconcileBootstrapPlatformUser(repository as never, { subjectId: 'legacy-account', email: 'op@edaya.test', emailVerified: false }, atomic)).toBeUndefined()
    expect(await reconcileBootstrapPlatformUser(repository as never, { subjectId: 'other-account', email: 'op@edaya.test', emailVerified: true }, atomic)).toBeUndefined()
    expect(users[0]?.permissions).toEqual([Permission.PLATFORM_USER_READ])
    expect(repository.save).not.toHaveBeenCalled()
  })

  test('rejects self-deactivation', async () => {
    const { repository, users } = createPlatformUserRepository()
    users.push(new PlatformUser({
      id: 'platform-op',
      subjectId: 'subject-op',
      email: 'op@edaya.test',
      permissions: [...ALL_PLATFORM_PERMISSIONS],
      isActive: true,
      createdBySubjectId: PLATFORM_BOOTSTRAP_SUBJECT_ID,
    }))

    await expect(deactivatePlatformUser(repository as never, platformActor(), 'platform-op', atomic))
      .rejects
      .toMatchObject({ code: 'PLATFORM_USER_SELF_DEACTIVATE' })
  })

  test('denies create when the caller lacks PLATFORM_USER_MANAGE', async () => {
    const { repository, users } = createPlatformUserRepository()
    users.push(new PlatformUser({ id: 'platform-op', subjectId: 'subject-op', email: 'op@edaya.test', permissions: [Permission.PLATFORM_USER_READ], isActive: true, createdBySubjectId: 'bootstrap' }))
    await expect(createPlatformUser(
      repository as never,
      platformActor(),
      { subjectId: 'sub-3', email: 'third@edaya.test' },
      atomic,
    )).rejects.toBeInstanceOf(AuthorizationError)
  })
})
