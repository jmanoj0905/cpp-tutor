/**
 * Renders the film: the page's own world, slowly.
 *
 *     node tools/film.mjs                    both cuts, into public/film
 *     node tools/film.mjs --draft wide       a quick look, into .film
 *     node tools/film.mjs --encode           only encodes the masters again
 *     node tools/film.mjs --first            only the first picture of each
 */

import { spawn } from 'node:child_process'
import { mkdirSync, statSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { bench, site } from './bench.mjs'

const args = process.argv.slice(2)
const draft = args.includes('--draft')
const again = args.includes('--encode')
const only = args.includes('--first')
const cuts = args.filter((a) => !a.startsWith('--'))
if (!cuts.length) cuts.push('wide', 'tall')

const SIZE = { wide: [1920, 1080], tall: [1080, 1920] }
// Half the time a frame lasts, as in a film camera.
const SHUTTER = 0.5
const GRAIN = 0.012
const SAMPLES = 72
// The same transfer curve as the page's canvas, so that the last frame of the
// film and the first of the page are the same colours.
const COLOR = 'setparams=color_primaries=bt709:color_trc=iec61966-2-1:colorspace=bt709:range=tv'

const work = `${site}.film`
const out = `${site}public/film`
mkdirSync(work, { recursive: true })
mkdirSync(out, { recursive: true })

const ffmpeg = (options, input) =>
  new Promise((done, fail) => {
    const p = spawn('ffmpeg', ['-hide_banner', '-loglevel', 'error', '-y', ...options], { stdio: [input ? 'pipe' : 'ignore', 'inherit', 'inherit'] })
    p.on('error', fail)
    p.on('close', (code) => (code ? fail(new Error(`ffmpeg ended with ${code}`)) : done()))
    input?.(p.stdin)
  })

/** The bench's page, and a place where it leaves what it made. */
async function lab(query, take) {
  const { page, close } = await bench(`lab.html${query}`, { width: 640, height: 640 })
  const server = createServer((request, response) => {
    const parts = []
    request.on('data', (p) => parts.push(p))
    request.on('end', () => take(Buffer.concat(parts)).then(() => response.end()))
  })
  await new Promise((r) => server.listen(0, '127.0.0.1', r))
  await page.waitForSelector('html[data-ready]', { timeout: 60000, state: 'attached' })
  return { page, url: `http://127.0.0.1:${server.address().port}/`, close: () => (server.close(), close()) }
}

/** The sound is worked out from the wide film. The tall one has the same times. */
async function sound() {
  let heard
  const { page, url, close } = await lab('', async (bytes) => void (heard = bytes))
  try {
    const rate = await page.evaluate((url) => window.lab.sound('wide', url), url)
    await ffmpeg(['-f', 'f32le', '-ar', `${rate}`, '-ac', '2', '-i', '-', '-c:a', 'pcm_s24le', `${work}/sound.wav`], (stdin) => stdin.end(heard))
  } finally {
    await close()
  }
}

async function render(cut) {
  const [width, height] = SIZE[cut].map((n) => (draft ? n / 3 : n))
  const samples = draft ? 6 : SAMPLES
  // Frames come in here one at a time and go out to ffmpeg.
  let take
  const { page, url, close } = await lab('?quality=best', (frame) => take(frame))
  try {
    const film = await page.evaluate(([w, h]) => (window.lab.size(w, h), window.lab.film), [width, height])
    const fps = draft ? 30 : film.fps
    const frames = Math.round(film.seconds * fps)
    const from = Date.now()
    await ffmpeg(
      [
        ...['-f', 'rawvideo', '-pix_fmt', 'rgba', '-s', `${width}x${height}`, '-r', `${fps}`, '-i', '-'],
        ...['-vf', `vflip,scale=out_color_matrix=bt709:out_range=tv,format=yuv444p10le,${COLOR}`],
        ...['-c:v', 'libx264', '-preset', 'fast', '-crf', draft ? '14' : '5', `${work}/${cut}${draft ? '-draft' : ''}.mkv`],
      ],
      async (stdin) => {
        take = (frame) => new Promise((r) => (stdin.write(frame) ? r() : stdin.once('drain', r)))
        for (let i = 0; i < frames; i++) {
          await page.evaluate(
            ([t, cut, samples, shutter, grain, url]) => {
              window.lab.frame(t, cut, samples, shutter, grain)
              return window.lab.send(url)
            },
            [i / fps, cut, samples, SHUTTER / fps, GRAIN, url],
          )
          if (i % 60 === 59 || i === frames - 1) console.log(`${cut} ${i + 1}/${frames}  ${((Date.now() - from) / 1000).toFixed(0)} s`)
        }
        stdin.end()
      },
    )
  } finally {
    await close()
  }
}

/** The film's first picture, for while the rest is on its way. */
async function first(cut) {
  const [width, height] = SIZE[cut]
  const { page, close } = await lab('?quality=best')
  try {
    const picture = await page.evaluate(
      ([cut, w, h, samples, shutter, grain]) => {
        window.lab.size(w, h)
        window.lab.frame(0, cut, samples, shutter, grain)
        return document.querySelector('canvas').toDataURL('image/webp', 0.9)
      },
      [cut, width, height, SAMPLES, SHUTTER / 60, GRAIN],
    )
    writeFileSync(`${out}/${cut}.webp`, Buffer.from(picture.split(',')[1], 'base64'))
  } finally {
    await close()
  }
}

async function encode(cut) {
  const master = `${work}/${cut}.mkv`
  const inputs = ['-i', master, '-i', `${work}/sound.wav`, '-map', '0:v', '-map', '1:a']
  const common = ['-c:a', 'aac', '-b:a', '128k', '-movflags', '+faststart']
  const to = (format) => ['-vf', `scale=flags=lanczos+accurate_rnd,format=${format},${COLOR}`]
  await ffmpeg([...inputs, ...to('yuv420p'), '-c:v', 'libx264', '-preset', 'veryslow', '-profile:v', 'high', '-crf', '21', '-g', '120', ...common, `${out}/${cut}.mp4`])
  await ffmpeg([
    ...inputs,
    ...to('yuv420p10le'),
    ...['-c:v', 'libsvtav1', '-preset', '4', '-crf', '31', '-g', '240', '-svtav1-params', 'tune=0:film-grain=4'],
    ...common,
    `${out}/${cut}-av1.mp4`,
  ])
  for (const f of [`${cut}.mp4`, `${cut}-av1.mp4`, `${cut}.webp`]) console.log(f, `${(statSync(`${out}/${f}`).size / 1e6).toFixed(2)} MB`)
}

if (!draft && !only) await sound()
for (const cut of cuts) {
  if (!draft) await first(cut)
  if (only) continue
  if (!again) await render(cut)
  if (!draft) await encode(cut)
}
