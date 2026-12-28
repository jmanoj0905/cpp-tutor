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
/** `options`: of the browser's context, and `film`: not seen yet; `path`; `quiet`: what the console may say;
 * `until`: what to wait for before it runs. */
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

/** The picture alone, without the page in front of it. */
const worldAlone = async (page, also = '') => {
  const style = await page.addStyleTag({ content: `main, .bar, .reel { visibility: hidden } ${also}` })
  const picture = await page.locator('.world').screenshot()
  await style.evaluate((s) => s.remove())
  return picture
}
/** Scrolls to where a beat is in place. */
const to = (page, beat) =>
  page.evaluate((b) => {
    const e = document.querySelector(`[data-beat=${b}]`)
    const room = e.offsetHeight - e.firstElementChild.offsetHeight
    scrollTo({ top: e.offsetTop + Math.max(0, room) / 2, behavior: 'instant' })
  }, beat)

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

check('links: the download has one side until it is pointed at', {}, async (page) => {
  // Not every browser hides the back of what is turned away.
  const sides = () => page.locator('#top .tile > span').evaluateAll((all) => all.map((side) => getComputedStyle(side).opacity))
  equal(await sides(), ['1', '0'], 'Its sides')
  await page.locator('#top .tile').hover()
  await page.waitForTimeout(100)
  equal(await sides(), ['1', '1'], 'Its sides as it turns')
  await page.mouse.move(5, 400)
  await page.waitForTimeout(1000)
  equal(await sides(), ['1', '0'], 'Its sides afterwards')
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

// The film

const filmAt = (page, t) => page.waitForFunction((t) => document.querySelector('.world video').currentTime > t, t, { timeout: 15000 })
const filmOver = (page, timeout = 15000) => page.waitForFunction(() => !document.documentElement.classList.contains('film'), null, { timeout })
/** How far two pictures are apart, 0 to 255: on average, and the worst pixel in a hundred. */
const apart = (page, a, b) =>
  page.evaluate(
    async (both) => {
      const [p, q] = await Promise.all(
        both.map(async (data) => {
          const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${data}`)).blob())
          const paper = new OffscreenCanvas(image.width, image.height).getContext('2d')
          paper.drawImage(image, 0, 0)
          return paper.getImageData(0, 0, image.width, image.height).data
        }),
      )
      const off = new Uint32Array(256)
      let sum = 0
      for (let i = 0; i < p.length; i += 4) {
        const d = Math.max(Math.abs(p[i] - q[i]), Math.abs(p[i + 1] - q[i + 1]), Math.abs(p[i + 2] - q[i + 2]))
        off[d]++
        sum += d
      }
      let [worst, left] = [255, p.length / 400]
      while ((left -= off[worst]) > 0) worst--
      return [sum / (p.length / 4), worst]
    },
    [a.toString('base64'), b.toString('base64')],
  )

// On this phone the film does not come out on whole pixels, and Chrome moves it by half of one.
for (const [shape, options, limits] of [['wide', {}, [3, 26]], ['tall', { size: [390, 844], isMobile: true, hasTouch: true }, [4, 50]]])
  check(`film, ${shape}: it plays, and the page goes on from its last picture`, { film: true, ...options }, async (page) => {
    yes((await now(page)).film, 'No film')
    equal(await page.evaluate(() => [...document.querySelectorAll('.bar .brand, .bar .get')].map((e) => +getComputedStyle(e).opacity)), [0, 0], 'The bar during the film')
    await filmAt(page, 2.5)
    equal(await page.evaluate(() => document.querySelector('.world video').currentSrc.includes(innerWidth > innerHeight ? 'wide' : 'tall')), true, 'The cut for this shape')
    equal(await page.locator('.caption').textContent(), 'int* p = new int[3];', 'The line it runs')
    await upOn(page, 'landing').catch(() => upOn(page, 'landing'))
    const at = await page.evaluate(() => document.querySelector('.world video').currentTime)
    yes(at > 8.6 && at < 9.4, `The words came at ${at}`)
    await filmOver(page)
    await live(page)
    await page.waitForTimeout(2500)
    const last = await worldAlone(page, '.world video { opacity: 1 !important; visibility: visible !important; transition: none !important }')
    const first = await worldAlone(page, '.world video { display: none }')
    const [mean, worst] = await apart(page, last, first)
    yes(mean < limits[0] && worst < limits[1], `The pictures are ${mean.toFixed(1)} apart, the worst ${worst}`)
    equal(await now(page).then(({ beat, y, tone }) => [beat, y, tone]), ['landing', 0, 'pink'], 'Where it leaves off')
  })

for (const [how, skip] of [
  ['the space bar', (page) => page.keyboard.press('Space')],
  ['scrolling', (page) => page.mouse.wheel(0, 200)],
  ['its button', (page) => page.getByRole('button', { name: 'Skip' }).click()],
])
  check(`film: ${how} skips it, and nothing moves later`, { film: true }, async (page) => {
    await filmAt(page, 0.8)
    await skip(page)
    await filmOver(page, 700)
    await live(page)
    await upOn(page, 'landing')
    const { y } = await now(page)
    yes(y < 260, `It is at ${y}`)
    await page.waitForTimeout(1500)
    equal((await now(page)).y, y, 'The place')
    equal(await page.evaluate(() => document.querySelector('.world video').paused), true, 'The film has stopped')
    // Once a visit is enough.
    await page.reload()
    equal((await now(page)).film, false, 'The film again')
  })

/** Notes when the film really starts, and lets the live world come `late` ms late. */
const late = (ms) => async (page) => {
  await page.route(/page\/stage\.ts|assets\/stage/, async (route) => {
    await new Promise((r) => setTimeout(r, ms))
    await route.continue().catch(() => {})
  })
  await page.addInitScript(() => document.addEventListener('playing', () => (window.started ??= performance.now()), { capture: true }))
}
const started = (page) => page.waitForFunction(() => window.started, null, { timeout: 6000 }).then((h) => h.jsonValue())

check('film: it holds its first picture until the live world is out of its way', { film: true, before: late(1200) }, async (page) => {
  yes((await now(page)).film, 'No film')
  const at = await started(page)
  yes(at > 1200, `It started after ${Math.round(at)} ms`)
})

for (const [when, ms] of [['in time', 0], ['in the middle of it', 3000]])
  check(`film: the graphics card has nothing else to do while it plays, when the live world comes ${when}`, {
    film: true,
    until: 'commit',
    before: async (page) => {
      await late(ms)(page)
      await page.addInitScript(() => {
        window.draws = []
        for (const name of ['drawArrays', 'drawElementsInstanced']) {
          const real = WebGL2RenderingContext.prototype[name]
          WebGL2RenderingContext.prototype[name] = function (...a) {
            const film = document.querySelector('.world video')
            if (!film.paused) window.draws.push(film.currentTime)
            return real.apply(this, a)
          }
        }
      })
    },
  }, async (page) => {
    await started(page)
    await filmOver(page)
    const draws = await page.evaluate(() => window.draws.filter((t) => t > 0.02 && t < 9.9))
    yes(!draws.length, `It drew ${draws.length} times, first at ${draws[0]}`)
    await live(page)
  })

check('film: it does not wait for the live world for ever', { film: true, before: late(60000), until: 'commit' }, async (page) => {
  const at = await started(page)
  yes(at < 3500, `It started after ${Math.round(at)} ms`)
})

check('film: when the live world never comes, the page goes on with still pictures', { film: true, before: late(40000), until: 'commit', quiet: /still pictures/ }, async (page) => {
  await started(page)
  await filmOver(page)
  const screen = () => page.evaluate(() => document.querySelector('.world').dataset.screen)
  equal(await screen(), 'film', 'Its last picture is the landing')
  await to(page, 'int')
  await upOn(page, 'int')
  equal(await screen(), 'pictures', 'Its last picture, further on')
  await page.waitForSelector('html.still', { timeout: 14000, state: 'attached' })
  equal(await page.evaluate(() => Math.abs(document.querySelector('[data-beat=int]').getBoundingClientRect().top) < 3), true, 'The place')
  yes(await page.locator('[data-beat=int] picture img').isVisible(), 'There is no picture')
  // Should it come after all, nobody wants it any more.
  await page.waitForResponse(/page\/stage\.ts|assets\/stage/, { timeout: 40000 })
  await page.waitForTimeout(3000)
  equal(await page.evaluate(() => [document.documentElement.className.includes('still'), document.querySelector('.world').dataset.world]), [true, 'none'], 'It stays so')
})

const NO_3D = (page) => page.addInitScript(() => { const get = HTMLCanvasElement.prototype.getContext; HTMLCanvasElement.prototype.getContext = function (kind, ...a) { return kind === 'webgl2' ? null : get.call(this, kind, ...a) } })
check('film: it plays, and leaves still pictures, where WebGL 2 does not work', { film: true, before: NO_3D, quiet: /still pictures|WebGL/i }, async (page) => {
  await filmAt(page, 9)
  equal((await now(page)).film, true, 'The film')
  await page.waitForSelector('html.still:not(.film)', { timeout: 4000, state: 'attached' })
  yes(await page.locator('#top picture img').isVisible(), 'There is no picture')
})

for (const [shape, options] of [['wide', {}], ['a wide window', { size: [1700, 700] }], ['tall', { size: [390, 844], isMobile: true, hasTouch: true, deviceScaleFactor: 3 }]])
  check(`film, ${shape}: the caret blinks while the first picture is held`, { film: true, before: late(60000), until: 'commit', ...options }, async (page) => {
    const caret = page.locator('.caret')
    await caret.waitFor({ state: 'visible', timeout: 2000 })
    await page.waitForLoadState('load')
    await page.waitForTimeout(200)
    const shot = async (opacity) => {
      const style = await page.addStyleTag({ content: `.caret { animation: none !important; opacity: ${opacity} !important }` })
      const picture = await page.screenshot({ scale: 'css' })
      await style.evaluate((e) => e.remove())
      return picture.toString('base64')
    }
    const both = [await shot(0), await shot(1)]
    const box = await caret.boundingBox()
    const dark = await page.evaluate(
      async ([both, { x, y, width, height }]) =>
        Promise.all(
          both.map(async (data) => {
            const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${data}`)).blob())
            const paper = new OffscreenCanvas(image.width, image.height).getContext('2d')
            paper.drawImage(image, 0, 0)
            const at = [Math.round(x) - 1, Math.round(y) - 1, Math.round(width) + 2, Math.round(height) + 2]
            const { data: p } = paper.getImageData(...at)
            const rows = new Set()
            for (let i = 0; i < p.length; i += 4) if (p[i] < 190) rows.add(Math.floor(i / 4 / at[2]))
            return rows.size / at[3]
          }),
        ),
      [both, box],
    )
    yes(dark[0] > 0.75, `Under the patch is no caret: ${dark[0].toFixed(2)} of its height`)
    equal(dark[1], 0, 'What is left of the caret')
    equal(await caret.evaluate((e) => getComputedStyle(e).animationIterationCount), 'infinite', 'It blinks')
    await started(page)
    await page.waitForTimeout(700)
    equal(await caret.isVisible(), false, 'It still blinks in the film')
  })

check('film: the keyboard reaches the sound without ending it', { film: true }, async (page) => {
  await filmAt(page, 0.3)
  for (let i = 0; i < 12 && !(await page.evaluate(() => document.activeElement.matches('.sound'))); i++) await page.keyboard.press('Tab')
  await page.keyboard.press('Enter')
  equal(await page.locator('.sound').getAttribute('aria-pressed'), 'true', 'The sound')
  equal((await now(page)).film, true, 'The film goes on')
})

check('film: whoever goes on to the links with the keyboard gets the page', { film: true }, async (page) => {
  await filmAt(page, 0.3)
  for (let i = 0; i < 12 && !(await page.evaluate(() => document.activeElement.closest('main'))); i++) await page.keyboard.press('Tab')
  equal(await page.evaluate(() => document.activeElement.firstElementChild?.textContent), 'Download for Mac', 'The first link')
  await filmOver(page, 500)
  await upOn(page, 'landing')
})

check('film: a phone that is turned gets the page, and the film that fits when it is asked for again', { film: true, size: [390, 844], isMobile: true, hasTouch: true }, async (page) => {
  const cut = () => page.evaluate(() => /(wide|tall)[\w-]*\.mp4/.exec(document.querySelector('.world video').currentSrc)?.[1])
  await filmAt(page, 0.5)
  equal(await cut(), 'tall', 'The film')
  await page.setViewportSize({ width: 844, height: 390 })
  await filmOver(page, 1000)
  await live(page)
  await upOn(page, 'landing')
  await page.locator('.reel .replay').click()
  await filmAt(page, 0.3)
  equal(await cut(), 'wide', 'The film after it was turned')
})

check('film: the page opens without it when it does not come', { film: true, until: 'commit', before: (page) => page.route(/film\/\w[\w-]*\.(mp4|webp)/, () => {}) }, async (page) => {
  await filmOver(page, 5500)
  await live(page)
  await upOn(page, 'landing')
})

check('film: the page opens without it when the browser will not play it', {
  film: true,
  before: (page) => page.addInitScript(() => { HTMLMediaElement.prototype.play = () => Promise.reject(new DOMException('No', 'NotAllowedError')) }),
}, async (page) => {
  await filmOver(page, 1500)
  await live(page)
  await upOn(page, 'landing')
})

check('film: it can be seen again, from the page', {}, async (page) => {
  await live(page)
  await to(page, 'film')
  await upOn(page, 'film')
  await page.waitForTimeout(1200)
  await page.getByRole('button', { name: 'Watch it again' }).click()
  await filmAt(page, 0.5)
  const is = await now(page)
  equal([is.film, is.y], [true, 0], 'The film, from the top')
  await filmOver(page)
  await upOn(page, 'landing')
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

// The player

const player = (page) => page.waitForSelector('.player [aria-live]:not(:empty)', { state: 'attached', timeout: 15000 })
const step = (page) => page.locator('.player .controls span').textContent()

for (const size of [[1440, 900], [390, 844]])
  check(`player: five programs from first step to last, each arrow where the words say, ${size.join(' by ')}`, { path: '#try', size }, async (page) => {
    await player(page)
    const tabs = page.getByRole('tablist', { name: 'Program' }).getByRole('tab')
    equal(await tabs.count(), 5, 'Programs')
    // An arrow glides to its new end; where that is, is what counts.
    await page.addStyleTag({ content: '.player svg > path { transition: none !important }' })
    let arrows = 0
    for (const tab of await tabs.all()) {
      await tab.click()
      const name = await tab.textContent()
      equal(await tab.getAttribute('aria-selected'), 'true', `${name} is open`)
      await page.getByRole('tab', { name: 'Memory' }).click()
      const { steps, drawn, wrong } = await page.evaluate(async () => {
        const all = (s, e = document) => [...e.querySelectorAll(s)]
        const [first, , next] = all('.player .controls button')
        const paper = document.querySelector('.player .paper')
        const box = (e) => e.getBoundingClientRect()
        /** What the words by a pointer name, on the screen. */
        const named = (dot) => {
          const says = dot.parentElement.textContent
          const node = says.match(/points to node (-?\d+)/)?.[1]
          if (node) return all('.heap li').find((li) => li.firstChild.data === node)
          const item = says.match(/points to \[(\d+)\]/)?.[1]
          if (item) return all('.heap td')[item]
          const whole = says.match(/refers to (\w+) in main\(\)/)?.[1]
          if (whole) return all('.variable', all('.frame').at(-1)).find((v) => v.querySelector('b').textContent === whole)
          return says.includes('freed') ? null : undefined
        }
        const wrong = []
        let [steps, drawn] = [0, 0]
        first.click()
        for (;;) {
          steps++
          const at = document.querySelector('.player .controls span').textContent
          if (!at.startsWith(`Step ${steps} of`)) wrong.push(`${at} came as number ${steps}`)
          const paths = all('svg > path', paper).map((p) => {
            const m = p.getScreenCTM()
            const end = (l) => p.getPointAtLength(l).matrixTransform(m)
            return { p, from: end(0), to: end(p.getTotalLength()) }
          })
          drawn += paths.length
          for (const dot of all('[data-pointer]', paper)) {
            const d = box(dot)
            const line = paths.find(({ from }) => Math.hypot(from.x - d.left - d.width / 2, from.y - d.top - d.height / 2) < 1.5)
            const target = named(dot)
            if (!line || target === undefined) {
              wrong.push(`${at}: ${dot.parentElement.textContent} has ${line ? 'no words' : 'no arrow'}`)
              continue
            }
            if (!target) continue
            const t = box(target)
            const { x, y } = line.to
            const off = Math.max(t.left - x, x - t.right, t.top - y, y - t.bottom)
            // On its edge: neither short of it nor inside.
            const inside = Math.min(x - t.left, t.right - x, y - t.top, t.bottom - y)
            if (off > 1.5 || inside > 1.5) wrong.push(`${at}: the arrow of ${dot.parentElement.querySelector('b').textContent} ends ${off.toFixed(1)} from ${target.textContent.slice(0, 20)}`)
          }
          if (next.getAttribute('aria-disabled') === 'true') break
          next.click()
          if (steps % 40 === 0) await new Promise(requestAnimationFrame)
        }
        return { steps, drawn, wrong }
      })
      if (wrong.length) throw new Wrong(`${name}: ${wrong.slice(0, 4).join('\n    ')}`)
      yes(steps > 9, `${name} has ${steps} steps`)
      arrows += drawn
    }
    yes(arrows > 100, `Only ${arrows} arrows`)
  })

check('player: the arrow keys step it where it fills the screen, and only there', {}, async (page) => {
  await live(page)
  await page.evaluate(() => document.querySelector('[data-player]').scrollIntoView())
  await player(page)
  await page.evaluate(() => scrollTo({ top: 0, behavior: 'instant' }))
  await upOn(page, 'landing')
  equal(await step(page), 'Step 10 of 11', 'Where it opens')
  await page.keyboard.press('ArrowRight')
  equal(await step(page), 'Step 10 of 11', 'After an arrow key on the landing')
  await to(page, 'try')
  await upOn(page, 'try')
  const { y } = await now(page)
  for (const [key, should] of [['ArrowRight', 11], ['ArrowLeft', 10], ['End', 11], ['ArrowRight', 11], ['Home', 1], ['ArrowLeft', 1]]) {
    await page.keyboard.press(key)
    equal(await step(page), `Step ${should} of 11`, `After ${key}`)
  }
  equal((await now(page)).y, y, 'The page')
})

check('player: it says so when it does not come', { path: '#try', quiet: /ERR_FAILED|did not load/, before: (page) => page.route(/data\/recursion|assets\/recursion/, (route) => route.abort()) }, async (page) => {
  await page.waitForFunction(() => document.querySelector('[data-player]').textContent.includes('did not load'), null, { timeout: 15000 })
})

// Without the live world

/** Every beat in turn: its picture is there and its words can be read. */
const pictures = async (page) => {
  const beats = await page.$$eval('.beat', (all) => all.map((b) => b.dataset.beat))
  equal(beats.length, 18, 'Beats')
  for (const beat of beats) {
    const at = page.locator(`.beat[data-beat=${beat}]`)
    await at.evaluate((b) => b.scrollIntoView())
    if (beat !== 'try') {
      const picture = at.locator('picture img')
      yes(await picture.isVisible(), `No picture at ${beat}`)
      await page.waitForFunction((b) => document.querySelector(`.beat[data-beat=${b}] picture img`).naturalWidth > 1000, beat, { timeout: 5000 }).catch(() => {
        throw new Wrong(`The picture at ${beat} is not there`)
      })
    }
    await page.waitForFunction(
      (b) => {
        let seen = 1
        for (let e = document.querySelector(`.beat[data-beat=${b}] :is(h1, h2)`); e; e = e.parentElement) seen *= +getComputedStyle(e).opacity
        return seen === 1
      },
      beat,
      { timeout: 2500 },
    ).catch(() => {
      throw new Wrong(`The words at ${beat} cannot be read`)
    })
  }
  equal(await page.locator('.world').isVisible() && (await page.locator('.world canvas').isVisible() || await page.locator('.world video').isVisible()), false, 'Something live')
}
/** Notes what is fetched. */
const fetching = (page) => {
  page.fetched = []
  page.on('request', (r) => page.fetched.push(new URL(r.url()).pathname))
}

check('still pictures for whoever wants less motion', { film: true, reducedMotion: 'reduce', before: fetching }, async (page) => {
  await pictures(page)
  equal(page.fetched.filter((f) => /film\/\w+\.(mp4|webp)|renderer|stage/.test(f)), [], 'Fetched for nothing')
  const step = page.getByRole('button', { name: 'Step →' })
  await step.click()
  yes((await page.locator('.player .result').textContent()).includes('Invalid read'), 'The player does not step')
  await page.locator('.bar .get').click()
  await page.waitForTimeout(200)
  equal(await page.evaluate(() => Math.abs(document.querySelector('#download').getBoundingClientRect().top) < 3), true, 'The link to the download')
})

check('still pictures as soon as less motion is asked for, in the film', { film: true }, async (page) => {
  await filmAt(page, 0.5)
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.waitForSelector('html.still:not(.film)', { timeout: 1000, state: 'attached' })
  await page.waitForFunction(() => document.querySelector('.world video').paused, null, { timeout: 2000 })
  await pictures(page)
})

check('still pictures as soon as less motion is asked for, on the page', { path: '#shapes' }, async (page) => {
  await live(page)
  await upOn(page, 'nodes')
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.waitForSelector('html.still', { timeout: 1000, state: 'attached' })
  equal(await page.evaluate(() => Math.abs(document.querySelector('[data-beat=nodes]').getBoundingClientRect().top) < 3), true, 'The place')
  await pictures(page)
})

check('still pictures without WebGL 2', { film: true, before: (page) => page.addInitScript(() => { delete window.WebGL2RenderingContext }) }, pictures)

check('still pictures when WebGL 2 is there but does not work', {
  quiet: /still pictures|WebGL/i,
  before: NO_3D,
}, async (page) => {
  await page.waitForSelector('html.still', { state: 'attached' })
  await pictures(page)
})

check('still pictures without script', { film: true, javaScriptEnabled: false }, async (page) => {
  for (const img of await page.locator('picture img').all()) {
    await img.scrollIntoViewIfNeeded()
    yes(await img.isVisible(), 'A picture is hidden')
  }
  yes(await page.locator('.player-place img').isVisible(), 'No picture of the app')
  equal(await page.locator('.reel button, .sound').evaluateAll((all) => all.filter((b) => b.getClientRects().length).length), 0, 'Buttons that do nothing')
})

check('still pictures when the script does not come', { film: true, quiet: /ERR_FAILED/, before: (page) => page.route(/src\/main\.ts|assets\/index[\w-]*\.js/, (route) => route.abort()) }, async (page) => {
  await pictures(page)
  yes(await page.locator('.bar .get').isVisible(), 'The bar is hidden')
  yes(await page.locator('.player-place img').isVisible(), 'No picture of the app')
  equal(await page.locator('.sound, .replay').evaluateAll((all) => all.filter((b) => b.getClientRects().length).length), 0, 'Buttons that do nothing')
})

check('graphics: the first picture is a sharp one, however soon it comes', {
  before: (page) =>
    page.addInitScript(() => {
      // The page believes that it opened at once.
      const now = performance.now.bind(performance)
      performance.now = () => now() / 50
      new MutationObserver((_, watch) => {
        const world = document.querySelector('.world')
        if (world?.dataset.world !== 'ready') return
        window.first = world.querySelector('canvas').width
        watch.disconnect()
      }).observe(document, { subtree: true, attributeFilter: ['data-world'] })
    }),
}, async (page) => {
  await live(page)
  equal(await page.evaluate(() => window.first >= innerWidth || window.first), true, 'Its width in pixels')
})

check('graphics that are too slow get less to do, and still draw', {
  before: (page) =>
    page.addInitScript(() => {
      const real = window.requestAnimationFrame.bind(window)
      window.requestAnimationFrame = (f) => real(() => setTimeout(() => f(performance.now()), 40))
    }),
}, async (page) => {
  await live(page)
  const canvas = () => page.evaluate(() => { const c = document.querySelector('.world canvas'); return [c.width, +(c.dataset.part ?? 1)] })
  const [before] = await canvas()
  const shake = async (n, until) => {
    for (let i = 0; i < n && !(await until()); i++) {
      await page.mouse.wheel(0, i % 40 < 20 ? 60 : -60)
      await page.waitForTimeout(40)
    }
  }
  await shake(260, async () => (await canvas())[1] <= 0.6)
  const [after, part] = await canvas()
  yes(part <= 0.6, `It still draws ${part} of the picture`)
  equal(after, before, 'The picture itself keeps its size')
  // And then the lighter way of drawing.
  await shake(300, () => page.locator('.world canvas[data-light]').count())
  yes(await page.locator('.world canvas[data-light]').count(), 'It never got the lighter way of drawing')
  const pictures = []
  for (const at of ['#memory', '#shapes']) {
    await page.evaluate((at) => document.querySelector(`.bar a[href="${at}"]`).click(), at)
    await page.waitForTimeout(2500)
    pictures.push(await worldAlone(page))
    equal((await canvas())[1], 1, 'What is drawn of the picture once it is at rest')
  }
  yes(!pictures[0].equals(pictures[1]), 'The picture is frozen')
  yes(pictures.every((p) => p.length > 100000), `The picture is empty: ${pictures.map((p) => p.length)} bytes`)
})

const lose = (page, back) =>
  page.evaluate((back) => {
    const e = document.querySelector('.world canvas').getContext('webgl2').getExtension('WEBGL_lose_context')
    e.loseContext()
    if (back) setTimeout(() => e.restoreContext(), 400)
  }, back)

check('graphics that come back go on where they were', { path: '#shapes', quiet: /CONTEXT_LOST|context lost/i }, async (page) => {
  await live(page)
  await upOn(page, 'nodes')
  await page.waitForTimeout(1200)
  const before = await worldAlone(page)
  await lose(page, true)
  await page.waitForTimeout(3500)
  equal(await page.evaluate(() => document.documentElement.classList.contains('live')), true, 'Live')
  const after = await worldAlone(page)
  // Two pictures of the same moment are as large as each other.
  yes(Math.abs(after.length / before.length - 1) < 0.02, `The picture is another: ${before.length} and ${after.length} bytes`)
})

check('graphics that stay away leave still pictures, at the same place', { path: '#shapes', quiet: /CONTEXT_LOST|context lost|still pictures/i }, async (page) => {
  await live(page)
  await upOn(page, 'nodes')
  await lose(page, false)
  await page.waitForSelector('html.still', { timeout: 9000, state: 'attached' })
  equal(await page.evaluate(() => Math.abs(document.querySelector('[data-beat=nodes]').getBoundingClientRect().top) < 3), true, 'The place')
  await pictures(page)
})

check('graphics that go away while the window lands leave the player', { quiet: /CONTEXT_LOST|context lost|still pictures/i }, async (page) => {
  await live(page)
  await to(page, 'window')
  await upOn(page, 'window')
  await player(page)
  const hidden = () => page.evaluate(() => getComputedStyle(document.querySelector('[data-player]')).opacity === '0')
  // Half way to the player, which waits behind the window.
  for (let i = 0; i < 40 && !(await hidden()); i++) {
    await page.mouse.wheel(0, 40)
    await page.waitForTimeout(80)
  }
  equal(await hidden(), true, 'The player waits')
  await lose(page, false)
  await to(page, 'try')
  await page.waitForTimeout(600)
  equal(await hidden(), false, 'The player is hidden while nobody knows')
  await page.waitForSelector('html.still', { timeout: 9000, state: 'attached' })
  equal(await hidden(), false, 'The player is hidden for good')
  await page.getByRole('button', { name: 'Step →' }).click()
  equal(await step(page), 'Step 11 of 11', 'After a click on Step')
})

// The words

const STORY = ['landing', 'int', 'copy', 'move', 'write', 'free', 'error', 'nodes', 'list', 'reverse', 'calls', 'table', 'window', 'try', 'made', 'film', 'maker', 'download']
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
          // The bar hides what is behind all of it only where it has a colour of its own.
          const bar = document.querySelector('.bar')
          const under = Math.max(...(bar.matches('.under *') ? [bar] : [...bar.children]).map((e) => e.getBoundingClientRect().bottom))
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
  check(`words stay where they are when a phone is turned or a window changes${reducedMotion === 'reduce' ? ', with still pictures' : ''}`, { size: [390, 844], reducedMotion }, async (page) => {
    if (reducedMotion !== 'reduce') await live(page)
    /** The beat that has the middle of the screen. */
    const at = () => page.evaluate(() => [...document.querySelectorAll('.beat')].find((b) => b.getBoundingClientRect().bottom > innerHeight / 2).dataset.beat)
    for (const beat of ['int', 'nodes', 'try', 'made', 'download']) {
      await to(page, beat)
      await page.waitForTimeout(300)
      for (const [width, height] of [[844, 390], [1280, 720], [390, 844], [1920, 1080], [390, 844]]) {
        await page.setViewportSize({ width, height })
        await page.waitForTimeout(250)
        equal(await at(), beat, `At ${width} by ${height}`)
        if (reducedMotion !== 'reduce') equal((await now(page)).beat, beat, `The words at ${width} by ${height}`)
      }
    }
    // At the top it stays at the top.
    await page.evaluate(() => scrollTo({ top: 0, behavior: 'instant' }))
    await page.waitForTimeout(200)
    await page.setViewportSize({ width: 844, height: 390 })
    await page.waitForTimeout(250)
    equal((await now(page)).y, 0, 'The top')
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
  const { film = false, path = '', quiet, size = [1440, 900], before, until = 'load', ...context } = options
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
    await page.goto(home + path, { waitUntil: until })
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
