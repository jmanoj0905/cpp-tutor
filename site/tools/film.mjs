/**
 * Renders the film: the page's own world, slowly.
 *
 *     node tools/film.mjs                    both cuts, into public/film
 *     node tools/film.mjs --draft wide       a quick look, into .film
 *     node tools/film.mjs --encode           only encodes the masters again
 */

import { spawn } from 'node:child_process'
import { existsSync, mkdirSync, statSync } from 'node:fs'
import { createServer } from 'node:http'
import { bench, site } from './bench.mjs'

const args = process.argv.slice(2)
const draft = args.includes('--draft')
const again = args.includes('--encode')
const cuts = args.filter((a) => !a.startsWith('--'))
if (!cuts.length) cuts.push('wide', 'tall')

const SIZE = { wide: [1920, 1080], tall: [1080, 1920] }
// Half the time a frame lasts, as in a film camera.
const SHUTTER = 0.5
const GRAIN = 0.012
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

async function render(cut) {
  const [width, height] = SIZE[cut].map((n) => (draft ? n / 3 : n))
  const samples = draft ? 6 : 72
  const { page, close } = await bench('lab.html?quality=best', { width: 640, height: 640 })
  // Frames come in here one at a time and go out to ffmpeg.
  let take
  const server = createServer((request, response) => {
    const parts = []
    request.on('data', (p) => parts.push(p))
    request.on('end', () => take(Buffer.concat(parts)).then(() => response.end()))
  })
  await new Promise((r) => server.listen(0, '127.0.0.1', r))
  try {
    await page.waitForSelector('html[data-ready]', { timeout: 60000, state: 'attached' })
    const film = await page.evaluate(([w, h]) => (lab.size(w, h), lab.film), [width, height])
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
              lab.frame(t, cut, samples, shutter, grain)
              return lab.send(url)
            },
            [i / fps, cut, samples, SHUTTER / fps, GRAIN, `http://127.0.0.1:${server.address().port}/`],
          )
          if (i % 60 === 59 || i === frames - 1) console.log(`${cut} ${i + 1}/${frames}  ${((Date.now() - from) / 1000).toFixed(0)} s`)
        }
        stdin.end()
      },
    )
  } finally {
    server.close()
    await close()
  }
}

async function encode(cut) {
  const master = `${work}/${cut}.mkv`
  const track = `${work}/sound.wav`
  const sound = existsSync(track)
  const inputs = ['-i', master, ...(sound ? ['-i', track, '-map', '0:v', '-map', '1:a'] : [])]
  const common = [...(sound ? ['-c:a', 'aac', '-b:a', '128k', '-shortest'] : ['-an']), '-movflags', '+faststart']
  const to = (format) => ['-vf', `scale=flags=lanczos+accurate_rnd,format=${format},${COLOR}`]
  await ffmpeg([...inputs, ...to('yuv420p'), '-c:v', 'libx264', '-preset', 'veryslow', '-profile:v', 'high', '-crf', '21', '-g', '120', ...common, `${out}/${cut}.mp4`])
  await ffmpeg([
    ...inputs,
    ...to('yuv420p10le'),
    ...['-c:v', 'libsvtav1', '-preset', '4', '-crf', '31', '-g', '240', '-svtav1-params', 'tune=0:film-grain=4'],
    ...common,
    `${out}/${cut}-av1.mp4`,
  ])
  await ffmpeg(['-i', master, '-frames:v', '1', '-c:v', 'libwebp', '-quality', '90', `${out}/${cut}.webp`])
  for (const f of [`${cut}.mp4`, `${cut}-av1.mp4`, `${cut}.webp`]) console.log(f, `${(statSync(`${out}/${f}`).size / 1e6).toFixed(2)} MB`)
}

for (const cut of cuts) {
  if (!again) await render(cut)
  if (!draft) await encode(cut)
}
