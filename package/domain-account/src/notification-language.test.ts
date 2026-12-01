import type { Account } from './model'
import type { NotificationLanguage, NotificationLanguageChange, NotificationLanguageRepositoryPort } from './notification-language'
import { describe, expect, it } from 'bun:test'
import { NotificationLanguageService } from './notification-language'

const account: Account = { id: 'account-1', status: 'active', name: '', securityVersion: 0, identifiers: [], createdAt: 0 }
const sessions = {
  async getSession(credential: string) {
    if (credential !== 'valid')
      throw new Error('reauthentication_required')
    return { account }
  },
}

function memoryRepository() {
  const state = { locale: null as NotificationLanguage, version: 0, synced: 0 }
  const repository: NotificationLanguageRepositoryPort = {
    async get() { return state.locale },
    async save(accountId, locale) {
      state.locale = locale
      state.version++
      return { accountId, locale, version: state.version }
    },
    async markSynced(_accountId, version) { state.synced = Math.max(state.synced, version) },
    async unsynced() { return state.synced < state.version ? [{ accountId: account.id, locale: state.locale, version: state.version }] : [] },
  }
  return { state, repository }
}

describe('notification language service', () => {
  it('reads and selects the signed-in account language and copies it to School', async () => {
    const { state, repository } = memoryRepository()
    const published: NotificationLanguageChange[] = []
    const service = new NotificationLanguageService(sessions, repository, async change => void published.push(change))

    expect(await service.read('valid')).toEqual({ locale: null })
    expect(await service.select('valid', 'en')).toEqual({ locale: 'en' })
    expect(await service.read('valid')).toEqual({ locale: 'en' })
    expect(published).toEqual([{ accountId: 'account-1', locale: 'en', version: 1 }])
    expect(state.synced).toBe(1)
  })

  it('keeps the choice when School is unavailable and publishes it on retry', async () => {
    const { state, repository } = memoryRepository()
    let available = false
    const published: NotificationLanguageChange[] = []
    const service = new NotificationLanguageService(sessions, repository, async (change) => {
      if (!available)
        throw new Error('school unavailable')
      published.push(change)
    })

    expect(await service.select('valid', 'fr')).toEqual({ locale: 'fr' })
    expect(state.synced).toBe(0)
    expect(await service.retryUnsynced()).toBe(0)

    available = true
    expect(await service.retryUnsynced()).toBe(1)
    expect(published).toEqual([{ accountId: 'account-1', locale: 'fr', version: 1 }])
    expect(await service.retryUnsynced()).toBe(0)
  })

  it('requires a session', async () => {
    const service = new NotificationLanguageService(sessions, memoryRepository().repository, undefined)
    await expect(service.read('expired')).rejects.toThrow('reauthentication_required')
    await expect(service.select('expired', 'en')).rejects.toThrow('reauthentication_required')
  })
})
