import type { Account } from './model'

/** `null` means "use the sending school's default". */
export type NotificationLanguage = 'fr' | 'en' | null

export interface NotificationLanguageChange {
  accountId: string
  locale: NotificationLanguage
  version: number
}

export interface NotificationLanguageRepositoryPort {
  get: (accountId: string) => Promise<NotificationLanguage>
  /** Stores the choice with the next version for this account and returns that change. */
  save: (accountId: string, locale: NotificationLanguage, now: number) => Promise<NotificationLanguageChange>
  /** Records that School stored `version`; an older acknowledgement never overwrites a newer one. */
  markSynced: (accountId: string, version: number) => Promise<void>
  /** Changes School has not acknowledged yet, oldest first. */
  unsynced: (limit: number) => Promise<NotificationLanguageChange[]>
}

/** Publishes a change to School's read copy. */
export type NotificationLanguageSyncPort = (change: NotificationLanguageChange) => Promise<void>

export interface NotificationLanguageSessions {
  getSession: (credential: string) => Promise<{ account: Account }>
}

/** Self-service account notification language, copied to School after each change. */
export class NotificationLanguageService {
  constructor(
    private readonly sessions: NotificationLanguageSessions,
    private readonly repository: NotificationLanguageRepositoryPort,
    private readonly sync: NotificationLanguageSyncPort | undefined,
    private readonly now: () => number = Date.now,
  ) {}

  async read(credential: string): Promise<{ locale: NotificationLanguage }> {
    const { account } = await this.sessions.getSession(credential)
    return { locale: await this.repository.get(account.id) }
  }

  async select(credential: string, locale: NotificationLanguage): Promise<{ locale: NotificationLanguage }> {
    const { account } = await this.sessions.getSession(credential)
    const change = await this.repository.save(account.id, locale, this.now())
    // A failed copy stays unsynced and the scheduled retry publishes it; the user's choice is already saved.
    await this.publish(change).catch(() => undefined)
    return { locale }
  }

  /** Publishes changes School has not acknowledged. Returns how many were acknowledged. */
  async retryUnsynced(limit = 200): Promise<number> {
    let acknowledged = 0
    for (const change of await this.repository.unsynced(limit)) {
      try {
        await this.publish(change)
        acknowledged++
      }
      catch {
        // Leave it for the next run.
      }
    }
    return acknowledged
  }

  private async publish(change: NotificationLanguageChange): Promise<void> {
    if (!this.sync)
      return
    await this.sync(change)
    await this.repository.markSynced(change.accountId, change.version)
  }
}
