// Provider-side check for both push fixtures. Never print assertion contents.
import assert from 'node:assert/strict'
import { verify } from 'node:crypto'

export async function checkAssertion(request, key, issuer) {
  const form = new URLSearchParams(await request.text())
  assert.ok(form.get('grant_type') === 'urn:ietf:params:oauth:grant-type:jwt-bearer')
  const [header, claims, signature, ...rest] = (form.get('assertion') ?? '').split('.')
  assert.ok(signature && !rest.length && verify('RSA-SHA256', Buffer.from(header + '.' + claims),
    key, Buffer.from(signature, 'base64url')))
  const jwt = JSON.parse(Buffer.from(claims, 'base64url'))
  assert.ok(jwt.iss === issuer && jwt.aud === request.url &&
    jwt.scope === 'https://www.googleapis.com/auth/firebase.messaging' && jwt.exp === jwt.iat + 3600)
  return jwt.iat
}
