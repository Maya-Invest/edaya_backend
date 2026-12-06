import { expect, spyOn, test } from 'bun:test'
import { createCloudflareEmailTransport, EmailSubmissionRejected } from '../src/transport'

test('cloudflare email transport classifies permanent recipient rejections and preserves transient errors', async () => {
  const errorLog = spyOn(console, 'error').mockImplementation(() => {})
  try {
    const permanent = createCloudflareEmailTransport({
      async send() {
        throw new Error('450 invalid recipient address')
      },
    })
    await expect(permanent.send({
      to: 'nobody@edaya.app',
      from: { email: 'no-reply@edayaplus.com' },
      subject: 'Code',
      text: '123456',
      html: '<p>123456</p>',
      idempotencyKey: 'perm-1',
    })).rejects.toBeInstanceOf(EmailSubmissionRejected)

    const transient = createCloudflareEmailTransport({
      async send() {
        throw new Error('upstream timeout')
      },
    })
    let caught: unknown
    try {
      await transient.send({
        to: 'user@edayaplus.com',
        from: { email: 'no-reply@edayaplus.com' },
        subject: 'Code',
        text: '123456',
        html: '<p>123456</p>',
        idempotencyKey: 'trans-1',
      })
    }
    catch (error) {
      caught = error
    }
    expect(caught).toBeInstanceOf(Error)
    expect(caught).not.toBeInstanceOf(EmailSubmissionRejected)
    expect(errorLog).toHaveBeenCalledTimes(2)
    const logged = String(errorLog.mock.calls[0]?.[0] ?? '')
    expect(logged).toContain('edaya.app')
    expect(logged).not.toContain('nobody@edaya.app')
    expect(logged).not.toContain('123456')
  }
  finally {
    errorLog.mockRestore()
  }
})
