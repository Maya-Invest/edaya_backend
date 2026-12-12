import { createInterface } from 'node:readline'
import { chromium } from '../../edaya_frontend/apps/webapp/node_modules/playwright/index.mjs'
const browser = await chromium.launch({ headless: true })
try {
  for await (const line of createInterface({
    input: process.stdin,
    crlfDelay: Infinity,
  })) {
    const { html, paper, orientation } = JSON.parse(line)
    const page = await browser.newPage({ javaScriptEnabled: false })
    try {
      await page.route('**/*', (route) => route.abort())
      await page.setContent(html)
      const bytes = await page.pdf({
        format: paper,
        printBackground: true,
        landscape: orientation === 'landscape',
        preferCSSPageSize: true,
      })
      process.stdout.write(bytes.toString('base64') + '\n')
    } finally {
      await page.close()
    }
  }
} finally {
  await browser.close()
}
