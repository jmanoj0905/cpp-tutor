// Takes the pictures of the app that the site shows: src/assets/shots/*.webp.
// Needs Docker, the recorder image and the built app (./run.sh).
//   node tools/shots.mjs
import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { homedir, tmpdir } from 'node:os'
import { join } from 'node:path'
import { bench, site } from './bench.mjs'

const app = `${homedir()}/.cache/cpp-tutor/dist/cpp-tutor.app/Contents/MacOS/cpp-tutor-app`
const examples = `${site}../crates/app/assets/examples`

// 1200 by 684 points is the shape of the page's own player.
const SHOTS = [
  { name: 'story', file: `${site}programs/story.cpp`, step: 10 },
  { name: 'list', file: `${examples}/reverse-list.cpp`, step: 40 },
  { name: 'calls', file: `${examples}/recursion.cpp`, step: 41, view: 'calls' },
  { name: 'error', file: `${site}programs/story.cpp`, step: 11 },
]
const WIDTH = 1600

const folder = mkdtempSync(join(tmpdir(), 'shots-'))
mkdirSync(`${site}src/assets/shots`, { recursive: true })
const { page, close } = await bench('404.html')
try {
  for (const { name, file, step, view = 'memory' } of SHOTS) {
    const png = join(folder, `${name}.png`)
    execFileSync(app, ['--shot', file, '--step', String(step), '--window', '1200x684', '--view', view, '--out', png], { stdio: 'pipe' })
    const webp = await page.evaluate(
      async ([png, width]) => {
        const picture = await createImageBitmap(await (await fetch(png)).blob())
        const canvas = new OffscreenCanvas(width, Math.round((picture.height * width) / picture.width))
        const c = canvas.getContext('2d')
        c.imageSmoothingQuality = 'high'
        c.drawImage(picture, 0, 0, canvas.width, canvas.height)
        const bytes = new Uint8Array(await (await canvas.convertToBlob({ type: 'image/webp', quality: 0.84 })).arrayBuffer())
        return btoa(Array.from(bytes, (b) => String.fromCharCode(b)).join(''))
      },
      [`data:image/png;base64,${readFileSync(png, 'base64')}`, WIDTH],
    )
    const bytes = Buffer.from(webp, 'base64')
    writeFileSync(`${site}src/assets/shots/${name}.webp`, bytes)
    console.log(`${name}: ${(bytes.length / 1000).toFixed(0)} kB`)
  }
} finally {
  await close()
  rmSync(folder, { recursive: true })
}
