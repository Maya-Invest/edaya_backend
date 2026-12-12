import os from 'node:os'
import { createServer } from 'node:http'
import { readFileSync, existsSync } from 'node:fs'
import { resolve, extname } from 'node:path'
import { pathToFileURL } from 'node:url'
import { keys, login, run, save, urls, web } from './session.mjs'

const { chromium } = await import(
  pathToFileURL(
    resolve(
      process.env.EDAYA_FRONTEND_ROOT ?? '../edaya_frontend',
      'apps/webapp/node_modules/playwright/index.mjs',
    ),
  )
)
const content = {
  '.html': 'text/html',
  '.js': 'text/javascript',
  '.css': 'text/css',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.woff2': 'font/woff2',
  '.json': 'application/json',
  '.webp': 'image/webp',
  '.ico': 'image/x-icon',
  '.wasm': 'application/wasm',
}
const cache = new Map()
let active
// Serve identical client assets in both arms. Change only the compile-time API origin.
const server = createServer((req, res) => {
  const path = new URL(req.url, web).pathname
  const asset = extname(path) ? path : '/200.html'
  const root = run + '/web-ts'
  const file = resolve(root, '.' + asset)
  if (!file.startsWith(root + '/')) return res.writeHead(403).end()
  const cacheKey = active + file
  if (!cache.has(cacheKey)) {
    let data
    try {
      data = readFileSync(file)
    } catch {
      return res.writeHead(404).end()
    }
    if (['.js', '.html', '.json'].includes(extname(file)))
      data = Buffer.from(data.toString().replaceAll(urls.ts, urls[active]))
    cache.set(cacheKey, data)
  }
  res.writeHead(200, {
    'Content-Type': content[extname(file)] ?? 'application/octet-stream',
    'Cache-Control': asset.includes('/immutable/')
      ? 'public, max-age=3600'
      : 'no-store',
  })
  res.end(cache.get(cacheKey))
})
const cookieFile = run + '/cookies.json'
const cookies = existsSync(cookieFile)
  ? JSON.parse(readFileSync(cookieFile))
  : {}
const routes = [
  ['Dashboard', '/dashboard', /30\s*(?:enrolled students|élèves inscrits)/i],
  ['Students', '/school/students', /Fanta\s+Aka|Aka\s+Fanta/i],
  ['Teachers', '/school/teachers', /Touré/i],
  ['Guardians', '/school/guardians', /Mariam\s+Koné|Koné\s+Mariam/i],
  [
    'Dashboard revisit',
    '/dashboard',
    /30\s*(?:enrolled students|élèves inscrits)/i,
  ],
]
const inspect = process.argv.includes('--inspect')
const count = inspect ? 1 : Number(process.env.WEB_PAIRS ?? 10)
const samples = []
const browser = await chromium.launch()
try {
  await new Promise((resolve) => server.listen(14173, '127.0.0.1', resolve))
  for (let i = inspect ? 0 : -1; i < count; i++) {
    for (const key of i % 2 ? [...keys].reverse() : keys) {
      active = key
      if (!cookies[key]) {
        cookies[key] = await login(key, 'staff', false)
        save(cookieFile, cookies)
      }
      const context = await browser.newContext({
        locale: 'en-US',
        timezoneId: 'UTC',
        viewport: { width: 1440, height: 960 },
        serviceWorkers: 'block',
      })
      await context.addCookies(
        cookies[key].map((line) => {
          const [pair] = line.split(';')
          const cut = pair.indexOf('=')
          return {
            name: pair.slice(0, cut),
            value: pair.slice(cut + 1),
            domain: '127.0.0.1',
            path: line.match(/;\s*path=([^;]+)/i)?.[1] ?? '/',
            httpOnly: /httponly/i.test(line),
            sameSite: 'Lax',
          }
        }),
      )
      const page = await context.newPage()
      const calls = []
      page.on('response', (r) => {
        const url = new URL(r.url())
        if (url.origin !== web) calls.push({ status: r.status(), url })
      })
      if (inspect)
        page.on('pageerror', (err) =>
          console.log('Client error', err.name, err.message.slice(0, 100)),
        )
      for (const [index, [name, path, pattern]] of routes.entries()) {
        calls.length = 0
        let status = 'ok'
        const load = os.loadavg()[0]
        const start = performance.now()
        try {
          const suffix =
            path === '/dashboard'
              ? '/get-school-overview'
              : '/directory/' + path.split('/').at(-1)
          await Promise.all([
            page.waitForResponse(
              (r) =>
                r
                  .url()
                  .split('?')[0]
                  .startsWith(urls[key] + '/core/') &&
                new URL(r.url()).pathname.endsWith(suffix) &&
                r.status() === 200,
              { timeout: 20000 },
            ),
            page.goto(web + path, {
              waitUntil: 'domcontentloaded',
              timeout: 30000,
            }),
          ])
          await page
            .getByText(pattern)
            .first()
            .waitFor({ state: 'visible', timeout: inspect ? 5000 : 15000 })
          await page.evaluate(
            () =>
              new Promise((done) =>
                requestAnimationFrame(() =>
                  requestAnimationFrame(() => done()),
                ),
              ),
          )
        } catch (e) {
          status = e.name
        }
        const ms = performance.now() - start
        const api = calls.filter((c) => c.url.origin === urls[key])
        const failures = api.filter((c) => c.status >= 400)
        if (
          calls.some(
            (c) =>
              Object.values(urls).includes(c.url.origin) &&
              c.url.origin !== urls[key],
          )
        )
          throw Error('Crossed backend origins')
        if (
          index === 0 &&
          !api.some(
            (c) =>
              c.url.pathname.endsWith('get-school-overview') &&
              c.status === 200,
          )
        )
          status = 'missing overview'
        if (failures.length) status = 'HTTP ' + failures[0].status
        if (inspect) {
          console.log(
            key,
            name,
            status,
            Math.round(ms),
            new URL(page.url()).pathname,
            api
              .map((c) => c.url.pathname.split('/').at(-1) + ' ' + c.status)
              .join(','),
          )
          console.log(
            (await page.locator('body').innerText())
              .replace(/\s+/g, ' ')
              .slice(0, 730),
          )
        }
        if (i >= 0)
          samples.push({
            name,
            key,
            round: i,
            status,
            ms,
            load,
            calls: api.length,
            failed: failures.length,
          })
      }
      await context.close()
      console.log(
        'Browser',
        key,
        i,
        samples
          .slice(-5)
          .map((v) => (v.status === 'ok' ? Math.round(v.ms) : v.status))
          .join(' '),
      )
    }
    if (!inspect)
      save(run + '/browser.json', { version: browser.version(), samples })
  }
} finally {
  server.close()
  await browser.close()
}
