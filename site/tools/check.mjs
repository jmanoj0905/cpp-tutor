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

// Sound

/** Counts what is played, before the page can. */
const counting = async (page) =>
  page.addInitScript(() => {
    window.played = 0
    window.contexts = []
    const start = AudioBufferSourceNode.prototype.start
    AudioBufferSourceNode.prototype.start = function (...a) {
      window.played++
      return start.apply(this, a)
    }
    window.AudioContext = class extends AudioContext {
      constructor(...a) {
        super(...a)
        window.contexts.push(this)
      }
    }
  })
const button = (page) => page.locator('.sound')
const label = async (page) => [(await button(page).textContent()).trim(), await button(page).getAttribute('aria-pressed')]

check('sound: the page is silent until it is asked for', { before: counting }, async (page) => {
  await live(page)
  equal(await label(page), ['Sound off', 'false'], 'The button')
  await page.mouse.wheel(0, 1500)
  await page.waitForTimeout(600)
  equal(await page.evaluate(() => [window.contexts.length, window.played]), [0, 0], 'Contexts made, sounds played')
})

check('sound: scrolling is heard once it is on, and not once it is off', { before: counting }, async (page) => {
  await live(page)
  await button(page).click()
  equal(await label(page), ['Sound on', 'true'], 'The button')
  await page.waitForFunction(() => window.contexts[0]?.state === 'running')
  // The wind runs all the time; what comes on top is what counts.
  await page.waitForTimeout(500)
  const before = await page.evaluate(() => window.played)
  for (let i = 0; i < 30; i++) {
    await page.mouse.wheel(0, 200)
    await page.waitForTimeout(30)
  }
  const after = await page.evaluate(() => window.played)
  yes(after - before > 8, `Only ${after - before} sounds on the way`)
  await button(page).click()
  equal(await label(page), ['Sound off', 'false'], 'The button after')
  await page.waitForFunction(() => window.contexts[0].state === 'suspended', null, { timeout: 4000 })
})

check('sound: the film has some, and hands over to the page', { film: true, before: counting }, async (page) => {
  await page.waitForFunction(() => document.querySelector('.world video').currentTime > 0.3)
  equal(await page.evaluate(() => document.querySelector('.world video').muted), true, 'Muted at first')
  await button(page).click()
  equal(await page.evaluate(() => document.querySelector('.world video').muted), false, 'Muted after the click')
  equal((await now(page)).film, true, 'The film goes on')
  await page.keyboard.press('Escape')
  await page.waitForFunction(() => document.querySelector('.world video').paused, null, { timeout: 2000 })
  equal(await label(page), ['Sound on', 'true'], 'The button after the film')
})

check('sound: a step in the player is a tile', { path: '#try', before: counting }, async (page) => {
  await page.waitForSelector('.player .controls span:text("Step")', { timeout: 10000 }).catch(() => {})
  await button(page).click()
  await page.waitForTimeout(500)
  const before = await page.evaluate(() => window.played)
  await page.getByRole('button', { name: 'Step →' }).click()
  yes((await page.evaluate(() => window.played)) > before, 'Nothing was heard')
})

// The words

const STORY = ['landing', 'int', 'copy', 'move', 'write', 'free', 'error', 'nodes', 'list', 'reverse', 'calls', 'table', 'window', 'try', 'made', 'film', 'maker', 'download']
/** Scrolls to where a beat is in place. */
const to = (page, beat) =>
  page.evaluate((b) => {
    const e = document.querySelector(`[data-beat=${b}]`)
    const room = e.offsetHeight - e.firstElementChild.offsetHeight
    scrollTo({ top: e.offsetTop + Math.max(0, room) / 2, behavior: 'instant' })
  }, beat)

/** Every line of text that is up now: where it is, its colour, and how much
 * contrast it needs. */
const lines = (page) =>
  page.evaluate(() => {
    const found = []
    for (const root of document.querySelectorAll('.bar, .beat.up .words, .reel')) {
      const texts = document.createTreeWalker(root, NodeFilter.SHOW_TEXT)
      while (texts.nextNode()) {
        const e = texts.currentNode.parentElement
        if (!texts.currentNode.data.trim() || !e.checkVisibility({ visibilityProperty: true })) continue
        const { color, fontSize, fontWeight } = getComputedStyle(e)
        // The other side of a tile.
        if (e.matches('.tile > span + span')) continue
        let seen = 1
        for (let p = e; p !== root.parentElement; p = p.parentElement) seen *= +getComputedStyle(p).opacity
        const range = document.createRange()
        range.selectNodeContents(texts.currentNode)
        for (const r of range.getClientRects()) {
          const large = parseFloat(fontSize) >= 24 || (parseFloat(fontSize) >= 18.6 && +fontWeight >= 700)
          if (r.width > 2) found.push({ text: texts.currentNode.data.trim().slice(0, 40), at: [r.left, r.top, r.right, r.bottom].map(Math.round), color: color.match(/[\d.]+/g).map(Number), seen, need: large ? 3 : 4.5 })
        }
      }
    }
    return found
  })
/** For each line, the share of what is behind it that it does not stand out from. */
const unreadable = async (page, all) => {
  const style = await page.addStyleTag({
    content: '*, *::before, *::after, ::marker { color: transparent !important; text-decoration-color: transparent !important; border-color: transparent !important; transition: none !important } .bar svg { fill: transparent !important }',
  })
  const picture = (await page.screenshot({ scale: 'css' })).toString('base64')
  await style.evaluate((s) => s.remove())
  return page.evaluate(
    async ([picture, all]) => {
      const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${picture}`)).blob())
      const paper = new OffscreenCanvas(image.width, image.height).getContext('2d', { willReadFrequently: true })
      paper.drawImage(image, 0, 0)
      const linear = (v) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)
      const light = ([r, g, b]) => 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
      return all.map(({ text, at: [l, t, r, b], color, seen, need }) => {
        const [x, y] = [Math.max(0, l), Math.max(0, t)]
        const [w, h] = [Math.min(image.width, r) - x, Math.min(image.height, b) - y]
        if (w < 1 || h < 1) return { text, bad: 0 }
        const { data } = paper.getImageData(x, y, w, h)
        let bad = 0
        for (let i = 0; i < data.length; i += 4) {
          const back = [data[i], data[i + 1], data[i + 2]]
          const front = back.map((v, c) => v + (color[c] - v) * seen * (color[3] ?? 1))
          const [p, q] = [light(back), light(front)]
          if ((Math.max(p, q) + 0.05) / (Math.min(p, q) + 0.05) < need) bad++
        }
        return { text, bad: bad / (data.length / 4) }
      })
    },
    [picture, all],
  )
}

for (const size of [[1440, 900], [1280, 633], [2560, 1080], [1024, 768], [768, 1024], [390, 844], [375, 553], [844, 390]])
  check(`words can be read on the picture, ${size.join(' by ')}`, { size, ...(size[0] < 900 && { isMobile: true, hasTouch: true }) }, async (page) => {
    await live(page)
    const poor = []
    for (const beat of STORY) {
      await to(page, beat)
      await upOn(page, beat)
      await page.waitForTimeout(1700)
      for (const { text, bad } of await unreadable(page, await lines(page))) if (bad > LOST) poor.push(`${beat}: ${Math.round(bad * 100)}% behind "${text}"`)
    }
    if (poor.length) throw new Wrong(poor.join('\n    '))
  })
/** This much may be behind a line that it does not stand out from: a seam of
 * the field, or a thread that passes. */
const LOST = 0.05

// The smallest is a laptop's window, four times as large as normal.
for (const size of [[1280, 633], [844, 340], [640, 360], [375, 553], [320, 480], [320, 180]])
  check(`words can all be reached, ${size.join(' by ')}`, { size }, async (page) => {
    await live(page)
    const missed = await page.evaluate(async () => {
      const missed = []
      const frame = () => new Promise((done) => requestAnimationFrame(done))
      for (const beat of document.querySelectorAll('.beat')) {
        const texts = document.createTreeWalker(beat.querySelector('.words'), NodeFilter.SHOW_TEXT)
        const all = []
        while (texts.nextNode()) if (texts.currentNode.data.trim() && texts.currentNode.parentElement.checkVisibility()) all.push(texts.currentNode)
        const seen = new Set()
        const range = document.createRange()
        const end = beat.offsetTop + beat.offsetHeight
        for (let y = Math.max(0, beat.offsetTop - innerHeight / 2); y < end; y += 30) {
          scrollTo({ top: y, behavior: 'instant' })
          await frame()
          if (!beat.matches('.up')) continue
          const under = document.querySelector('.bar').getBoundingClientRect().bottom
          for (const t of all) {
            range.selectNodeContents(t)
            // A line's box is higher than its letters.
            ;[...range.getClientRects()].forEach((r, i) => r.top + r.height * 0.15 >= under && r.bottom - r.height * 0.15 <= innerHeight && seen.add(`${all.indexOf(t)} ${i}`))
          }
        }
        for (const t of all) {
          range.selectNodeContents(t)
          for (let i = 0; i < range.getClientRects().length; i++) if (!seen.has(`${all.indexOf(t)} ${i}`)) missed.push(`${beat.dataset.beat}: line ${i + 1} of "${t.data.trim().slice(0, 40)}"`)
        }
      }
      return missed
    })
    if (missed.length) throw new Wrong(missed.join('\n    '))
  })

for (const reducedMotion of ['no-preference', 'reduce'])
  check(`words and all else fit the width of the screen${reducedMotion === 'reduce' ? ', with still pictures' : ''}`, { reducedMotion }, async (page) => {
    for (const width of [320, 360, 390, 481, 768, 821, 989, 1024, 1440, 2560]) {
      await page.setViewportSize({ width, height: 800 })
      await page.waitForTimeout(250)
      const wide = await page.evaluate(() => {
        const over = [...document.querySelectorAll('.bar *, .words, .words *, .player-place, .reel *')].filter((e) => {
          const r = e.getBoundingClientRect()
          return r.width && e.checkVisibility() && (r.right > innerWidth + 1 || r.left < -1)
        })
        return [document.documentElement.scrollWidth, ...over.map((e) => `${e.tagName}.${e.className}: ${e.textContent.trim().slice(0, 30)}`)]
      })
      equal(wide, [width], `At ${width} pixels`)
    }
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
