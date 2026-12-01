import { Buffer } from 'node:buffer'
import { createCipheriv, createDecipheriv, createHmac, randomBytes } from 'node:crypto'

export function createInvitationSecurity(secret: string | Buffer) {
  const key = (purpose: string) => createHmac('sha256', secret).update(`edaya/invitations/v1/${purpose}`).digest()
  const lookupKey = key('lookup')
  const envelopeKey = key('envelope')
  return {
    generate() {
      return randomBytes(32).toString('base64url')
    },
    digest(token: string) {
      const canonical = token.trim()
      return `l1:${createHmac('sha256', lookupKey).update(canonical).digest('hex')}`
    },
    seal(context: string, value: string) {
      const iv = randomBytes(12)
      const cipher = createCipheriv('aes-256-gcm', envelopeKey, iv)
      cipher.setAAD(Buffer.from(context))
      const ciphertext = Buffer.concat([cipher.update(value, 'utf8'), cipher.final()])
      return Buffer.concat([iv, cipher.getAuthTag(), ciphertext]).toString('base64url')
    },
    open(context: string, envelope: string) {
      const data = Buffer.from(envelope, 'base64url')
      const decipher = createDecipheriv('aes-256-gcm', envelopeKey, data.subarray(0, 12))
      decipher.setAAD(Buffer.from(context))
      decipher.setAuthTag(data.subarray(12, 28))
      return Buffer.concat([decipher.update(data.subarray(28)), decipher.final()]).toString('utf8')
    },
  }
}

export type InvitationSecurity = ReturnType<typeof createInvitationSecurity>
// Standalone service fixtures have no persistent store or deployment credentials.
export const transientInvitationSecurity = createInvitationSecurity(randomBytes(32))
