import type { AccountDatabase } from './repository'
import { createHash, randomUUID } from 'node:crypto'
import { sql } from 'drizzle-orm'
import { rows } from './repository'

/** Account-owned transactions: a School outage cannot roll back revocation. */
export function accountAdministration(db: AccountDatabase) {
  return {
    async sessionActive(subjectId: string, sessionId: string) {
      return rows(await db.execute(sql`SELECT s.digest FROM identity.session s JOIN identity.account a ON a.id=s.account_id WHERE a.id=${subjectId} AND a.status='active' AND s.data->>'id'=${sessionId} AND s.expires_at>${Date.now()} AND (s.data->>'securityVersion')::integer=a.security_version`)).length === 1
    },
    async find(email: string) {
      const [account] = rows<{ id: string, status: string }>(await db.execute(sql`SELECT a.id,a.status FROM identity.account a JOIN identity.identifier i ON i.account_id=a.id WHERE i.kind='email' AND i.value=${email.trim().toLowerCase()} AND i.revoked_at IS NULL`))
      if (!account)
        return undefined
      const identifiers = rows<{ kind: 'email' | 'phone', value: string }>(await db.execute(sql`SELECT kind,value FROM identity.identifier WHERE account_id=${account.id} AND revoked_at IS NULL ORDER BY kind,value`))
      const [security] = rows<{ enabled: boolean }>(await db.execute(sql`SELECT data->>'secret' IS NOT NULL AS enabled FROM identity.security WHERE account_id=${account.id}`))
      const [sessions] = rows<{ count: string }>(await db.execute(sql`SELECT count(*) AS count FROM identity.session WHERE account_id=${account.id} AND expires_at>${Date.now()}`))
      return { subjectId: account.id, email: email.trim().toLowerCase(), status: account.status, identifiers, totpEnabled: security?.enabled ?? false, activeSessions: Number(sessions?.count ?? 0) }
    },
    async revokeSessions(input: { subjectId: string, operatorId: string, requestId: string, reason: string }) {
      const digest = createHash('sha256').update(JSON.stringify([input.subjectId, input.reason])).digest('hex')
      return db.transaction(async (tx) => {
        // Share the authentication lock; concurrent sign-in must observe the new security version.
        await tx.execute(sql`SELECT pg_advisory_xact_lock(hashtextextended('edaya:account-auth',0))`)
        const [previous] = rows<{ id: string, digest: string }>(await tx.execute(sql`SELECT id,digest FROM identity.platform_operator_command WHERE operator_id=${input.operatorId} AND request_id=${input.requestId}`))
        if (previous) {
          if (previous.digest !== digest)
            throw new Error('ACCOUNT_COMMAND_CONFLICT')
          return { eventId: previous.id }
        }
        const updated = rows(await tx.execute(sql`UPDATE identity.account SET security_version=security_version+1 WHERE id=${input.subjectId} RETURNING id`))
        if (!updated.length)
          throw new Error('ACCOUNT_NOT_FOUND')
        await tx.execute(sql`DELETE FROM identity.session WHERE account_id=${input.subjectId}`)
        await tx.execute(sql`DELETE FROM identity.pending WHERE account_id=${input.subjectId}`)
        const eventId = randomUUID()
        await tx.execute(sql`INSERT INTO identity.platform_operator_command (id,operator_id,request_id,digest,subject_id,reason,created_at) VALUES (${eventId},${input.operatorId},${input.requestId},${digest},${input.subjectId},${input.reason},${new Date().toISOString()}::timestamptz)`)
        return { eventId }
      })
    },
    async projectEvents(accept: (event: { id: string, actorId: string, action: string, resourceId: string, reason: string, createdAt: string }) => Promise<void>) {
      const events = rows<{ id: string, operator_id: string, subject_id: string, reason: string, created_at: Date | string }>(await db.execute(sql`SELECT * FROM identity.platform_operator_command WHERE projected_at IS NULL ORDER BY created_at LIMIT 100`))
      for (const event of events) {
        await accept({ id: event.id, actorId: event.operator_id, action: 'platform.account.sessions-revoked', resourceId: event.subject_id, reason: event.reason, createdAt: new Date(event.created_at).toISOString() })
        await db.execute(sql`UPDATE identity.platform_operator_command SET projected_at=now() WHERE id=${event.id}`)
      }
    },
  }
}
