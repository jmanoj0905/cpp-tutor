/** A Vite server and Google Chrome without a window, its GPU on, for the tools
 * here. Chrome gets a profile of its own. */

import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright-core'
import { createServer } from 'vite'

export const site = fileURLToPath(new URL('..', import.meta.url))

export async function browser() {
  return chromium.launch({
    channel: 'chrome',
    args: ['--use-angle=metal', '--enable-gpu', '--ignore-gpu-blocklist', '--force-color-profile=srgb'],
  })
}

/** Opens a page of the site as it is in the repository. */
export async function bench(path, { width = 1440, height = 900, scale = 1, ...context } = {}) {
  const server = await createServer({ root: site, logLevel: 'error', server: { hmr: false, watch: null, port: 5230 } })
  await server.listen()
  const chrome = await browser()
  const page = await chrome.newPage({ viewport: { width, height }, deviceScaleFactor: scale, ...context })
  page.on('console', (m) => ['error', 'warning'].includes(m.type()) && console.error(`${m.type()}: ${m.text()}`))
  page.on('pageerror', (e) => console.error(`page: ${e.message}`))
  await page.goto(new URL(path, server.resolvedUrls.local[0]).href)
  return {
    page,
    close: async () => {
      await chrome.close()
      await server.close()
    },
  }
}
