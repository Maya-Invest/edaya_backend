import assert from 'node:assert/strict'
import { createInterface } from 'node:readline/promises'
import { chromium } from '../../edaya_frontend/apps/webapp/node_modules/playwright/index.mjs'

const [origin, variant] = process.argv.slice(2)
assert.equal(new URL(origin).hostname, '127.0.0.1')
const browser = await chromium.launch({ headless: true })
try {
  const page = await browser.newPage()
  page.setDefaultTimeout(12000)
  const failures = []
  const routes = new Set()
  await page.route('**/*', (route) =>
    new URL(route.request().url()).origin === origin
      ? route.continue()
      : route.abort(),
  )
  page.on('pageerror', (err) => failures.push(err.name))
  page.on('response', (res) => {
    const path = new URL(res.url()).pathname
    if (path.startsWith('/core/') || path.startsWith('/auth/')) {
      if (res.ok()) routes.add(path)
      else if (!(path === '/auth/edaya/session' && res.status() === 401)) {
        failures.push(path + ' ' + res.status())
        console.error('Unexpected API response', path, res.status())
      }
    }
  })
  await page.goto(origin + '/')
  await page
    .getByRole('combobox', { name: /^(Language|Langue)$/ })
    .selectOption('en')
  await page.getByRole('heading', { name: 'Platform sign in' }).waitFor()
  await page.getByLabel('Email address').fill('test-user@example.com')
  const sent = page.waitForResponse((res) =>
    res.url().endsWith('/auth/edaya/otp/start'),
  )
  await page.getByRole('button', { name: 'Continue', exact: true }).click()
  assert.ok((await sent).ok())
  const field = page.getByLabel('Verification code', { exact: true })
  await field.waitFor()
  const codes = createInterface({ input: process.stdin, terminal: false })
  process.stdout.write('otp\n')
  const message = await codes[Symbol.asyncIterator]().next()
  codes.close()
  assert.ok(!message.done)
  await field.fill(message.value)
  await page.getByRole('button', { name: 'Continue', exact: true }).click()
  await page.getByText('Platform usage', { exact: true }).waitFor()
  await page
    .locator('dt')
    .filter({ hasText: /^Schools$/ })
    .locator('+ dd')
    .filter({ hasText: /^3$/ })
    .waitFor()
  await page.goto(origin + '/tenants')
  await page.getByText('École Eden', { exact: true }).first().waitFor()
  await page.getByText('Academy', { exact: true }).first().waitFor()
  await page.reload()
  await page.getByText('École Eden', { exact: true }).first().waitFor()
  assert.equal(routes.has('/core/platform/metrics/overview'), variant === 'on')
  assert.equal(routes.has('/core/platform/metrics/get'), variant === 'off')
  assert.equal(
    routes.has('/core/platform/metrics/attention'),
    variant === 'off',
  )
  assert.equal(
    routes.has('/core/platform/schools/with-organizations'),
    variant === 'on',
  )
  assert.equal(routes.has('/core/platform/schools/list'), variant === 'off')
  await page.goto(origin + '/users')
  await page
    .getByRole('button', { name: 'View limited@example.test' })
    .first()
    .click()
  await page
    .getByRole('heading', { name: 'Permissions', exact: true })
    .waitFor()
  assert.ok(routes.has('/core/platform-users'))
  await page.goto(origin + '/settings?tab=schools')
  await page
    .getByText('Portrait size limit (bytes)', { exact: true })
    .first()
    .waitFor()
  await page
    .locator('dd')
    .filter({ hasText: /524,288/ })
    .first()
    .waitFor()
  assert.ok(routes.has('/core/platform/settings/get'))
  assert.deepEqual(failures, [])
} finally {
  await browser.close()
}
