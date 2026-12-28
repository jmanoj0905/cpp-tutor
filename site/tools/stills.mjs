/**
 * Renders the pictures that are not live. Into public/stills, for everyone who
 * does not get the live world: each beat as it is when its words are up, wide
 * and tall. Into public: the picture that is shown where the page is shared,
 * and the icons.
 *
 *     node tools/stills.mjs               all of them
 *     node tools/stills.mjs list share    only these: beats, share, icons
 */

import { copyFileSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { bench, site } from './bench.mjs'

const only = process.argv.slice(2)
const out = `${site}public/stills`
mkdirSync(out, { recursive: true })
const SIZE = { wide: [1920, 1080], tall: [1080, 1920] }
const SAMPLES = 72

const beats = [...readFileSync(`${site}index.html`, 'utf8').matchAll(/data-beat="(\w+)"/g)].map((m) => m[1])
const save = (file, data) => {
  writeFileSync(file, Buffer.from(data.split(',')[1], 'base64'))
  return statSync(file).size
}

const wanted = (name) => !only.length || only.includes(name)
const kilo = (file) => `${(statSync(file).size / 1000).toFixed(0)} kB`

let total = 0
// The player needs no picture, and stands in for its own.
const drawn = [...beats.entries()].filter(([, beat]) => beat !== 'try' && wanted(beat))
if (drawn.length) {
  const lab = await bench('lab.html?quality=best', { width: 640, height: 640 })
  try {
    await lab.page.waitForSelector('html[data-ready]', { timeout: 60000, state: 'attached' })
    for (const [u, beat] of drawn)
      for (const [cut, [width, height]] of Object.entries(SIZE)) {
        const picture = await lab.page.evaluate(
          ([u, w, h, samples]) => {
            window.lab.size(w, h)
            window.lab.draw('page', [u, w / h], samples)
            return document.querySelector('canvas').toDataURL('image/webp', 0.8)
          },
          [u, width, height, SAMPLES],
        )
        total += save(`${out}/${beat}-${cut}.webp`, picture)
      }
  } finally {
    await lab.close()
  }
  copyFileSync(`${site}src/assets/shots/error.webp`, `${out}/app.webp`)
  console.log(`${drawn.length} beats: ${(total / 1e6).toFixed(2)} MB`)
}

if (wanted('share')) {
  // The landing itself, with nothing to press and larger words.
  const file = `${site}public/share.jpg`
  const { page, close } = await bench('404.html', { width: 1200, height: 630 })
  try {
    await page.evaluate(() => sessionStorage.setItem('film', 'seen'))
    await page.goto(new URL('/', page.url()).href)
    await page.addStyleTag({
      content: `:root { --h1: 90px; --down: 100px; --edge: 56px } #top .words { width: 100% }
        .bar { padding-top: 30px; font-size: 26px } .brand svg { width: 36px }
        .bar > :not(.brand), .reel, #top p { display: none !important }`,
    })
    await page.waitForSelector('.world[data-world=ready]', { timeout: 20000, state: 'attached' })
    // Until the picture is as good as it gets.
    await page.waitForTimeout(4000)
    await page.screenshot({ path: file, type: 'jpeg', quality: 86 })
  } finally {
    await close()
  }
  console.log(`share.jpg: ${kilo(file)}`)
}

if (wanted('icons')) {
  const { page, close } = await bench('404.html', { width: 180, height: 180 })
  try {
    const logo = readFileSync(`${site}public/favicon.svg`, 'utf8')
    // iPhones round the corners themselves.
    for (const [name, size, svg] of [['icon-48', 48, logo], ['apple-touch-icon', 180, logo.replace(/ rx="\d+"/, '')]]) {
      await page.setViewportSize({ width: size, height: size })
      await page.setContent(`<style>body { margin: 0 } svg { display: block; width: 100vw }</style>${svg}`)
      await page.screenshot({ path: `${site}public/${name}.png`, omitBackground: true })
      console.log(`${name}.png: ${kilo(`${site}public/${name}.png`)}`)
    }
  } finally {
    await close()
  }
}
