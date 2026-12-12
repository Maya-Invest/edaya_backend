import { readFileSync, writeFileSync, existsSync, mkdirSync } from 'node:fs'
import { resolve } from 'node:path'

process.umask(0o077)
export const run = resolve('.local/bench')
mkdirSync(run, { recursive: true })
export const keys = ['ts', 'rust']
export const web = 'http://127.0.0.1:14173'
export const urls = {
  ts: 'http://127.0.0.1:14981',
  rust: 'http://127.0.0.1:14982',
}
const fixture = JSON.parse(readFileSync('tests/demo-ci.json'))
export const school = fixture.schoolId
export const year = '2025-ci'
const { staffMembers, teachers, guardians } = fixture.entities
const actors = {
  staff: staffMembers[0],
  teacher: teachers[0],
  guardian: guardians[0],
}
export const localFile = run + '/private.json'
export const save = (file, data) =>
  writeFileSync(file, JSON.stringify(data), { mode: 0o600 })

export async function login(key, role, native = true) {
  const post = async (path, data) => {
    const response = await fetch(urls[key] + '/auth/edaya/' + path, {
      method: 'POST',
      redirect: 'error',
      signal: AbortSignal.timeout(15000),
      headers: {
        'content-type': 'application/json',
        origin: web,
        ...(native && { 'x-edaya-client': 'native' }),
      },
      body: JSON.stringify(data),
    })
    if (!response.ok) throw Error([key, role, path, response.status].join(' '))
    return {
      data: await response.json(),
      cookies: response.headers.getSetCookie(),
    }
  }
  const {
    data: { challenge },
  } = await post('otp/start', {
    kind: 'email',
    channel: 'email',
    value: actors[role].email,
    requestId: crypto.randomUUID(),
  })
  const {
    data: { otp },
  } = await post('testing/otp', { challenge })
  const { data, cookies } = await post('otp/verify', { challenge, code: otp })
  if (native ? !data.token : !cookies.length)
    throw Error(key + ' ' + role + ' unregistered or missing session')
  return native ? data.token : cookies
}

export async function sessions(roles = Object.keys(actors)) {
  const store = existsSync(localFile)
    ? JSON.parse(readFileSync(localFile))
    : { ts: {}, rust: {} }
  for (const key of keys) {
    const base = urls[key]
    for (const role of roles) {
      const renewal = store[key][role]?.renewal ?? (await login(key, role))
      const auth = await fetch(base + '/auth/edaya/access-token', {
        method: 'POST',
        headers: {
          authorization: 'Bearer ' + renewal,
          'x-edaya-client': 'native',
          'content-type': 'application/json',
          origin: web,
        },
        body: JSON.stringify({ resource: base }),
      })
      if (!auth.ok) throw Error(key + ' ' + role + ' token ' + auth.status)
      const { accessToken } = await auth.json()
      const response = await fetch(base + '/core/authorization/profiles', {
        headers: { authorization: 'Bearer ' + accessToken },
      })
      if (!response.ok)
        throw Error(key + ' ' + role + ' profiles ' + response.status)
      const { profiles } = await response.json()
      const profile = profiles.find(
        (p) => p.actorId === actors[role].id && p.schoolId === school,
      )
      if (!profile)
        throw Error(
          key +
            ' ' +
            role +
            ' missing matched profile. Found ' +
            profiles.length,
        )
      store[key][role] = {
        renewal,
        accessToken,
        actorId: profile.actorId,
        kind: profile.kind,
        schoolId: school,
        year,
        base,
      }
      save(localFile, store)
    }
  }
  return store
}
