import type { BusinessPreferences, BusinessPreferencesRepository, BusinessProfileScope } from '@edaya/core'
import type { SQL } from 'drizzle-orm'
import { sql } from 'drizzle-orm'
import { transactionContext } from '../lib/transaction'

interface Executor { execute: (query: SQL) => Promise<unknown> }
export class PostgresBusinessPreferences implements BusinessPreferencesRepository {
  constructor(private readonly db: Executor) {}
  private async rows<T>(query: SQL): Promise<T[]> {
    const result = await ((transactionContext.getStore() as Executor | undefined) ?? this.db).execute(query)
    return (Array.isArray(result) ? result : (result as { rows: T[] }).rows) as T[]
  }

  async get(s: BusinessProfileScope) {
    const [row] = await this.rows<{ preferences: BusinessPreferences }>(sql`SELECT preferences FROM notify.profile_preferences
      WHERE school_id=${s.schoolId} AND kind=${s.kind} AND profile_id=${s.profileId} AND subject_id=${s.subjectId}`)
    return row?.preferences
  }

  async save(s: BusinessProfileScope, prefs: BusinessPreferences, changed: Partial<BusinessPreferences> = prefs) {
    await this.rows(sql`INSERT INTO notify.profile_preferences AS existing VALUES (${s.schoolId},${s.kind},${s.profileId},${s.subjectId},${JSON.stringify(prefs)}::jsonb)
      ON CONFLICT (school_id,kind,profile_id,subject_id) DO UPDATE SET preferences=existing.preferences || ${JSON.stringify(changed)}::jsonb`)
  }

  async reserve(s: BusinessProfileScope, kind: 'email' | 'phone', value: string, id: string, digest: string) {
    await this.rows(sql`DELETE FROM notify.contact_challenges WHERE created_at < now()-interval '1 day'`)
    const [quota] = await this.rows<{ allowed: boolean }>(sql`SELECT count(*)<5 AND coalesce(max(created_at)<now()-interval '60 seconds',true) AS allowed
      FROM notify.contact_challenges WHERE (subject_id=${s.subjectId} OR (kind=${kind} AND value=${value})) AND created_at>now()-interval '1 hour'`)
    if (!quota?.allowed)
      return false
    await this.rows(sql`UPDATE notify.contact_challenges SET consumed=true WHERE school_id=${s.schoolId} AND profile_kind=${s.kind} AND profile_id=${s.profileId} AND subject_id=${s.subjectId} AND kind=${kind} AND NOT consumed`)
    await this.rows(sql`INSERT INTO notify.contact_challenges (id,school_id,profile_kind,profile_id,subject_id,kind,value,digest) VALUES (${id},${s.schoolId},${s.kind},${s.profileId},${s.subjectId},${kind},${value},${digest})`)
    return true
  }

  async confirm(s: BusinessProfileScope, challenge: string, digest: string) {
    const [row] = await this.rows<{ kind: 'email' | 'phone', value: string, consumed: boolean }>(sql`UPDATE notify.contact_challenges
      SET attempts=attempts+1, consumed=(digest=${digest}) WHERE id=${challenge} AND school_id=${s.schoolId} AND profile_kind=${s.kind}
      AND profile_id=${s.profileId} AND subject_id=${s.subjectId} AND NOT consumed AND attempts<5 AND expires_at>now() RETURNING kind,value,consumed`)
    return row?.consumed ? row : undefined
  }
}
