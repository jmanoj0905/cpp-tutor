/**
 * Uses the page as a visitor would, in Google Chrome.
 *
 *     node tools/check.mjs              everything, on the built site
 *     node tools/check.mjs --dev links  only what has "links" in its name, on the source
 */

import { existsSync } from 'node:fs'
import { createServer, preview } from 'vite'
import { browser, site } from './bench.mjs'

const args = process.argv.slice(2)
const dev = args.includes('--dev')
const wanted = args.filter((a) => !a.startsWith('--')).join(' ')

if (!dev && !existsSync(`${site}dist/index.html`)) throw new Error('Nothing is built. Run npm run build first, or use --dev.')
const server = dev
  ? await createServer({ root: site, logLevel: 'error', server: { hmr: false, watch: null, port: 5240 } })
  : await preview({ root: site, logLevel: 'error', preview: { port: 5250 } })
if (dev) await server.listen()
const home = server.resolvedUrls.local[0]
const chrome = await browser()

class Wrong extends Error {}
const equal = (is, should, what) => {
  if (JSON.stringify(is) !== JSON.stringify(should)) throw new Wrong(`${what}: ${JSON.stringify(is)}, not ${JSON.stringify(should)}`)
}
const yes = (is, what) => {
  if (!is) throw new Wrong(what)
}

const checks = []
/** `options`: of the browser's context, and `film`: not seen yet; `path`; `quiet`: what the console may say. */
const check = (name, options, run) => checks.push({ name, options, run })

/** What the visitor sees now. */
const now = (page) =>
  page.evaluate(() => {
    const up = document.querySelector('.beat.up')
    return {
      beat: up?.dataset.beat ?? null,
      hash: location.hash,
      tone: document.documentElement.dataset.tone,
      film: document.documentElement.classList.contains('film'),
      focus: document.activeElement === document.body ? '' : document.activeElement.textContent.trim(),
      y: Math.round(scrollY),
    }
  })
const upOn = (page, beat) => page.waitForSelector(`.beat[data-beat=${beat}].up`, { timeout: 6000, state: 'attached' })
const live = (page) => page.waitForSelector('.world[data-world=ready]', { timeout: 20000, state: 'attached' })

// Links to the chapters

check('links in the bar go to where the words are up', {}, async (page) => {
  await live(page)
  for (const [name, beat, heading] of [['Shapes', 'nodes', 'A linked list, as it lies in memory.'], ['How it was made', 'made', 'How it was made.'], ['Try it', 'try', 'Try it here.']]) {
    await page.getByRole('navigation').getByRole('link', { name, exact: true }).click()
    await upOn(page, beat)
    const is = await now(page)
    equal(is.focus, heading, `Focus after ${name}`)
    yes(is.hash.length > 1, `No address for ${name}`)
  }
})

check('links keep the way back', {}, async (page) => {
  await live(page)
  await page.getByRole('navigation').getByRole('link', { name: 'Shapes' }).click()
  await upOn(page, 'nodes')
  await page.locator('.bar .get').click()
  await upOn(page, 'download')
  await page.goBack()
  await upOn(page, 'nodes')
  await page.goBack()
  await upOn(page, 'landing')
  equal((await now(page)).hash, '', 'Address on the landing')
})

check('links to the top leave a clean address', { path: '#shapes' }, async (page) => {
  await live(page)
  await page.getByRole('link', { name: 'cpp-tutor', exact: true }).click()
  await upOn(page, 'landing')
  equal(await page.evaluate(() => location.href.includes('#')), false, 'A hash in the address')
})

check('links from elsewhere open at the chapter, without the film', { film: true, path: '#download' }, async (page) => {
  await live(page)
  await upOn(page, 'download')
  const is = await now(page)
  equal([is.film, is.tone], [false, 'pink'], 'Film and tone')
})

check('links are reached with the keyboard, words and all', {}, async (page) => {
  await live(page)
  const seen = []
  for (let i = 0; i < 40 && seen.at(-1) !== 'Read the source'; i++) {
    await page.keyboard.press('Tab')
    const is = await page.evaluate(() => {
      const a = document.activeElement
      const words = a.closest('.words')
      return { text: a.textContent.trim(), words: !!words, beat: a.closest('.beat')?.dataset.beat ?? null }
    })
    seen.push(is.text)
    if (!is.words) continue
    await upOn(page, is.beat)
    await page.waitForTimeout(1800)
    const clear = await page.evaluate(() => {
      const a = document.activeElement
      const b = a.getBoundingClientRect()
      const at = document.elementFromPoint(b.left + b.width / 2, b.top + b.height / 2)
      let seen = 1
      for (let e = a; e; e = e.parentElement) seen *= +getComputedStyle(e).opacity
      return { inView: b.top > 50 && b.bottom < innerHeight, onTop: a.contains(at) || at?.contains(a), seen: seen > 0.94 }
    })
    equal(clear, { inView: true, onTop: true, seen: true }, `${is.text} under the keyboard`)
  }
  yes(['Try it here', 'Watch it again', 'Portfolio', 'LinkedIn', 'Read the source'].every((t) => seen.includes(t)), `Only reached ${seen.join(', ')}`)
})

// The run

let failed = 0
const picked = checks.filter((c) => c.name.includes(wanted))
for (const { name, options, run } of picked) {
  const { film = false, path = '', quiet, size = [1440, 900], before, ...context } = options
  const place = await chrome.newContext({ viewport: { width: size[0], height: size[1] }, ...context })
  const page = await place.newPage()
  const said = []
  page.on('console', (m) => ['error', 'warning'].includes(m.type()) && !quiet?.test(m.text()) && said.push(`${m.type()}: ${m.text()}`))
  page.on('pageerror', (e) => said.push(`thrown: ${e.message}`))
  page.on('response', (r) => r.status() >= 400 && said.push(`${r.status()} ${r.url()}`))
  if (!film) await page.addInitScript(() => { try { sessionStorage.setItem('film', 'seen') } catch {} })
  const from = Date.now()
  try {
    await before?.(page)
    await page.goto(home + path)
    await run(page)
    if (said.length) throw new Wrong(`The console says:\n    ${said.slice(0, 6).join('\n    ')}`)
    console.log(`ok    ${name}  ${((Date.now() - from) / 1000).toFixed(1)} s`)
  } catch (e) {
    failed++
    console.log(`WRONG ${name}\n    ${e.message.split('\n').slice(0, 7).join('\n    ')}`)
  }
  await place.close()
}
await chrome.close()
await server.close()
console.log(failed ? `${failed} of ${picked.length} wrong` : `All ${picked.length} fine`)
process.exit(failed ? 1 : 0)
