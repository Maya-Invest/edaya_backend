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
  const seen = new Set()
  page.on('pageerror', (err) => failures.push(err.name))
  await page.route('**/*', (route) =>
    new URL(route.request().url()).origin === origin
      ? route.continue()
      : route.abort(),
  )
  page.on('response', (res) => {
    const path = new URL(res.url()).pathname
    if (path.startsWith('/core/') || path.startsWith('/auth/')) {
      if (
        !res.ok() &&
        !(path === '/auth/edaya/session' && res.status() === 401) &&
        !(
          [
            '/core/directory/students',
            '/core/directory/guardians',
            '/core/directory/teachers',
            '/core/directory/staff',
          ].includes(path) && res.status() === 304
        )
      ) {
        failures.push(path + ' ' + res.status())
        console.error('Unexpected API response', path, res.status())
      } else if (res.ok()) seen.add(path)
    }
  })
  await page.goto(origin + '/login')
  const panel = page.getByTestId('auth-panel').filter({ visible: true }).first()
  await panel.getByTestId('auth-identifier').fill('test-user@example.com')
  await panel.getByTestId('auth-submit').click()
  const field = panel.getByTestId('auth-code')
  await field.waitFor()
  const codes = createInterface({ input: process.stdin, terminal: false })
  process.stdout.write('otp\n')
  const message = await codes[Symbol.asyncIterator]().next()
  codes.close()
  assert.ok(!message.done)
  await field.fill(message.value)
  const loaded = page.waitForResponse((res) =>
    res.url().endsWith('/core/queries/get-school-overview'),
  )
  await panel.getByTestId('auth-submit').click()
  const dashboard = await loaded
  assert.equal(dashboard.status(), 200)
  const snapshot = await dashboard.json()
  assert.equal(snapshot.kpis.studentCount, 3)
  await page.waitForLoadState('networkidle')
  assert.equal(new URL(page.url()).pathname, '/dashboard')
  for (const path of [
    'authorization/profiles',
    'authorization/effective-grants',
  ])
    assert.ok(seen.has('/core/' + path), path)
  for (const path of [
    'queries/get-academic-context',
    'queries/get-app-shell-counts',
  ])
    assert.equal(seen.has('/core/' + path), variant === 'default', path)
  for (const path of [
    'queries/get-staff-shell-supplement',
    'entities/academic-years/list',
    'entities/academic-periods/list',
  ])
    assert.equal(seen.has('/core/' + path), variant === 'combined', path)
  await page.getByText('School eden', { exact: false }).first().waitFor()
  await page
    .getByRole('link', { name: 'Class A', exact: true })
    .first()
    .waitFor()
  const list = page.waitForResponse(
    (res) => new URL(res.url()).pathname === '/core/directory/students',
  )
  await page
    .locator('a[href*="/school/students"]')
    .getByText('3', { exact: true })
    .first()
    .click()
  assert.equal((await list).status(), 200)
  for (const name of ['Ann Test', 'Ben Test', 'Unrelated Test'])
    await page.getByText(name, { exact: true }).first().waitFor()
  const familyPage = page.waitForResponse(
    (res) => new URL(res.url()).pathname === '/core/directory/guardians',
  )
  await page
    .locator('a[href*="/school/guardians"]')
    .filter({ visible: true })
    .first()
    .click()
  const family = await familyPage
  assert.equal(family.status(), 200)
  assert.equal((await family.json()).total, 1)
  await page.getByText('Alex Test', { exact: true }).first().waitFor()
  await page.waitForLoadState('networkidle')
  const teacherPage = page.waitForResponse(
    (res) => new URL(res.url()).pathname === '/core/directory/teachers',
  )
  await page
    .locator('a[href*="/school/teachers"]')
    .filter({ visible: true })
    .first()
    .click()
  const teacher = await teacherPage
  assert.equal(teacher.status(), 200)
  assert.equal((await teacher.json()).total, 1)
  await page.getByText('Jules Cole', { exact: true }).first().waitFor()
  await page.waitForLoadState('networkidle')
  const staffPage = page.waitForResponse(
    (res) => new URL(res.url()).pathname === '/core/directory/staff',
  )
  await page
    .locator('a[href*="/school/staff"]')
    .filter({ visible: true })
    .first()
    .click()
  const staff = await staffPage
  assert.equal(staff.status(), 200)
  assert.equal((await staff.json()).total, 1)
  await page.getByText('Amina Test', { exact: true }).first().waitFor()
  await page.waitForLoadState('networkidle')
  assert.deepEqual(failures, [])
} finally {
  await browser.close()
}
