import type { AdministrationDependencies } from './context'
import { AdministrationPolicy } from './policy'

/** Claims references durably; no provider call occurs inside the business transaction. */
export async function drainAdministrationMail(deps: AdministrationDependencies) {
  if (!deps.mail)
    return
  const items = await deps.atomic.execute(() => deps.store.pendingOutbox(20))
  for (const work of items) {
    if (work.kind !== 'administration.email' || !['creation-invitation', 'ownership-transfer'].includes(work.resourceType)) {
      await deps.atomic.execute(() => deps.store.markOutbox(work.id, 'uncertain', 'OUTBOX_KIND_UNSUPPORTED'))
      continue
    }
    const kind = work.resourceType as 'creation-invitation' | 'ownership-transfer'
    const policy = new AdministrationPolicy(deps.store)
    let payload: { email: string, locale: 'en' | 'fr', token: string, expiresAt: string } | undefined
    await deps.atomic.execute(async () => {
      const record = await deps.store.get(kind, work.resourceId)
      if (!record || record.data.status !== 'pending' || record.data.deliveryVersion !== work.version || Date.parse(record.data.expiresAt) <= Date.now() || !record.data.encryptedToken) {
        await deps.store.markOutbox(work.id, 'completed')
        return
      }
      const settings = await policy.settings()
      const active = !record.schoolId || (await policy.school(record.schoolId)).active
      if (!active || !settings.accountInvitationsEnabled || (kind === 'creation-invitation' && !settings.creationInvitationsEnabled)) {
        await deps.store.markOutbox(work.id, 'retry', 'POLICY_PAUSED')
        return
      }
      // Mark the uncertain boundary before I/O. A crash cannot cause automatic duplicate mail.
      await deps.store.put(kind, record.id, { ...record.data, delivery: 'uncertain', deliveryFailure: 'DELIVERY_UNCERTAIN' }, record.revision, record.schoolId)
      payload = { email: record.data.email, locale: record.data.locale, token: deps.security.open(`administration:${record.id}`, record.data.encryptedToken), expiresAt: record.data.expiresAt }
    }, { lockKeys: [`administration:${kind}:${work.resourceId}`] })
    if (!payload)
      continue
    let delivery: 'sent' | 'failed' | 'uncertain' = 'uncertain'
    try {
      delivery = await deps.mail.send({ ...payload, idempotencyKey: work.id, kind }) ?? 'sent'
    }
    catch { /* Only a stable code is persisted; provider exceptions may contain the token. */ }
    await deps.atomic.execute(async () => {
      const record = await deps.store.get(kind, work.resourceId)
      if (record && record.data.status === 'pending' && record.data.deliveryVersion === work.version)
        await deps.store.put(kind, record.id, { ...record.data, delivery, deliveryFailure: delivery === 'sent' ? null : delivery === 'failed' ? 'DELIVERY_REJECTED' : 'DELIVERY_UNCERTAIN', encryptedToken: null }, record.revision, record.schoolId)
      await deps.store.markOutbox(work.id, delivery === 'uncertain' ? 'uncertain' : 'completed', delivery === 'sent' ? undefined : delivery === 'failed' ? 'DELIVERY_REJECTED' : 'DELIVERY_UNCERTAIN')
    }, { lockKeys: [`administration:${kind}:${work.resourceId}`] })
  }
}
