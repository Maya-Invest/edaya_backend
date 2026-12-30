// Disposable Miniflare Worker. All outbound HTTP is intercepted by the test.
const encode = text => new TextEncoder().encode(text)
const base64 = bytes => btoa(String.fromCharCode(...bytes))
  .replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '')
const part = value => base64(encode(JSON.stringify(value)))
const oauth = 'https://oauth2.googleapis.com/token'

const grants = new Map()
export default {
  async fetch(request, env) {
    const { at, issuer, key, project, ids, reuse } = await request.json()
    const jwk = JSON.parse(env.KEYS)[key]
    let signatures = 0
    async function authorize() {
      const pair = await crypto.subtle.importKey('jwk', jwk,
        { name: 'RSASSA-PKCS1-v1_5', hash: 'SHA-256' }, false, ['sign'])
      const input = part({ alg: 'RS256', typ: 'JWT' }) + '.' + part({
        iss: issuer, scope: 'https://www.googleapis.com/auth/firebase.messaging',
        aud: oauth, iat: at, exp: at + 3600,
      })
      const signature = await crypto.subtle.sign('RSASSA-PKCS1-v1_5', pair, encode(input))
      signatures++
      const response = await fetch(oauth, {
        method: 'POST', body: new URLSearchParams({
          grant_type: 'urn:ietf:params:oauth:grant-type:jwt-bearer',
          assertion: input + '.' + base64(new Uint8Array(signature)),
        }),
      })
      if (response.status === 503) return null
      if (!response.ok) throw Error('Unexpected OAuth fixture status')
      return response.json()
    }
    // Only completed grants cross events. Deliveries in a batch may share
    // work while this fetch owns its I/O.
    let refresh
    async function prepare() {
      if (!reuse) return authorize()
      const identity = JSON.stringify([project, issuer, jwk.n, jwk.e])
      const previous = grants.get(identity)
      if (previous && at < previous.refreshAt) return previous
      grants.delete(identity)
      refresh ??= authorize()
      const grant = await refresh
      if (!grant) return null
      grants.set(identity, { ...grant, refreshAt: at + grant.expires_in - 60 })
      return grant
    }
    async function send(grant, deliveryId) {
      const response = await fetch('https://fcm.googleapis.com/v1/projects/' + project + '/messages:send', {
        method: 'POST', headers: { authorization: 'Bearer ' + grant.access_token, 'content-type': 'application/json' },
        body: JSON.stringify({ message: { token: 'fixture-device', data: { deliveryId } } }),
      })
      if (response.headers.has('x-fixture-drop')) throw new TypeError('Lost provider reply')
      return response.json()
    }
    async function deliver(deliveryId) {
      const grant = await prepare()
      if (!grant) return 'retry'
      try {
        return (await send(grant, deliveryId)).name ? 'accepted' : 'uncertain'
      } catch {
        return 'uncertain'
      }
    }
    const outcomes = await Promise.all(ids.map(deliver))
    return Response.json({ signatures, outcomes })
  },
}
