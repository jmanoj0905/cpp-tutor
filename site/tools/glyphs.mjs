/**
 * Draws the characters the 3D world writes with: a sheet of distances to each
 * outline, which stays sharp at any size.
 *
 *     node tools/glyphs.mjs     writes src/assets/glyphs.png
 */

import { readFileSync, writeFileSync } from 'node:fs'
import { deflateSync } from 'node:zlib'
import { browser, site } from './bench.mjs'

// The same numbers as in src/gl/shaders.ts.
const [CW, CH, COLUMNS, ROWS, EM, SPREAD] = [56, 96, 16, 6, 64, 8]
// JetBrains Mono: characters are .6 em wide, capitals .73 em high.
const [ADVANCE, CAPS] = [0.6, 0.73]
const FINE = 8

const font = readFileSync(`${site}/src/assets/fonts/mono-bold.woff2`).toString('base64')
const chrome = await browser()
const page = await chrome.newPage()
const sheet = await page.evaluate(
  async ({ font, CW, CH, COLUMNS, ROWS, EM, SPREAD, ADVANCE, CAPS, FINE }) => {
    const face = new FontFace('glyphs', `url(data:font/woff2;base64,${font})`)
    document.fonts.add(await face.load())
    const [w, h] = [CW * FINE, CH * FINE]
    const c = new OffscreenCanvas(w, h).getContext('2d', { willReadFrequently: true })
    c.font = `${EM * FINE}px glyphs`
    c.textAlign = 'left'
    const out = new Uint8Array(CW * COLUMNS * CH * ROWS)

    // Squared distance to the nearest zero, a row at a time (Felzenszwalb).
    const line = (f, n, d) => {
      const v = new Int32Array(n)
      const z = new Float64Array(n + 1)
      let k = 0
      z[0] = -Infinity
      z[1] = Infinity
      for (let q = 1; q < n; q++) {
        let s
        do s = (f[q] + q * q - f[v[k]] - v[k] * v[k]) / (2 * q - 2 * v[k])
        while (s <= z[k] && --k > -1)
        v[++k] = q
        z[k] = s
        z[k + 1] = Infinity
      }
      k = 0
      for (let q = 0; q < n; q++) {
        while (z[k + 1] < q) k++
        d[q] = (q - v[k]) ** 2 + f[v[k]]
      }
    }
    const distance = (inside) => {
      const g = new Float64Array(w * h)
      for (let i = 0; i < w * h; i++) g[i] = inside(i) ? 0 : 1e12
      const [f, d] = [new Float64Array(Math.max(w, h)), new Float64Array(Math.max(w, h))]
      for (let x = 0; x < w; x++) {
        for (let y = 0; y < h; y++) f[y] = g[y * w + x]
        line(f, h, d)
        for (let y = 0; y < h; y++) g[y * w + x] = d[y]
      }
      for (let y = 0; y < h; y++) {
        line(g.subarray(y * w, y * w + w), w, d)
        for (let x = 0; x < w; x++) g[y * w + x] = d[x]
      }
      return g
    }

    for (let n = 0; n < COLUMNS * ROWS; n++) {
      const char = n === COLUMNS * ROWS - 1 ? '\u2192' : String.fromCharCode(32 + n)
      c.fillStyle = '#000'
      c.fillRect(0, 0, w, h)
      c.fillStyle = '#fff'
      c.fillText(char, w / 2 - (ADVANCE / 2) * EM * FINE, h / 2 + (CAPS / 2) * EM * FINE)
      const ink = c.getImageData(0, 0, w, h).data
      const out_ = distance((i) => ink[i * 4] > 127)
      const in_ = distance((i) => ink[i * 4] <= 127)
      for (let y = 0; y < CH; y++) {
        for (let x = 0; x < CW; x++) {
          let sum = 0
          for (const [a, b] of [[-1, -1], [0, -1], [-1, 0], [0, 0]]) {
            const i = (y * FINE + FINE / 2 + b) * w + x * FINE + FINE / 2 + a
            sum += Math.sqrt(in_[i]) - Math.sqrt(out_[i])
          }
          const d = sum / 4 / FINE
          const at = (Math.floor(n / COLUMNS) * CH + y) * CW * COLUMNS + (n % COLUMNS) * CW + x
          out[at] = Math.round(Math.min(Math.max(0.5 + d / (2 * SPREAD), 0), 1) * 255)
        }
      }
    }
    return [...out]
  },
  { font, CW, CH, COLUMNS, ROWS, EM, SPREAD, ADVANCE, CAPS, FINE },
)
await chrome.close()

/** An 8 bit grey PNG, each row with the filter that packs best. */
function png(width, height, grey) {
  const table = Array.from({ length: 256 }, (_, n) => {
    for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1
    return n >>> 0
  })
  const crc = (b) => {
    let c = 0xffffffff
    for (const v of b) c = table[(c ^ v) & 255] ^ (c >>> 8)
    return (c ^ 0xffffffff) >>> 0
  }
  const chunk = (type, data) => {
    const b = Buffer.alloc(data.length + 12)
    b.writeUInt32BE(data.length, 0)
    b.write(type, 4, 'latin1')
    data.copy(b, 8)
    b.writeUInt32BE(crc(b.subarray(4, data.length + 8)), data.length + 8)
    return b
  }
  const head = Buffer.alloc(13)
  head.writeUInt32BE(width, 0)
  head.writeUInt32BE(height, 4)
  head[8] = 8
  const rows = []
  for (let y = 0; y < height; y++) {
    const at = (x, up) => (x < 0 || y - up < 0 ? 0 : grey[(y - up) * width + x])
    const paeth = (a, b, c) => {
      const p = a + b - c
      const [pa, pb, pc] = [Math.abs(p - a), Math.abs(p - b), Math.abs(p - c)]
      return pa <= pb && pa <= pc ? a : pb <= pc ? b : c
    }
    const guess = [
      () => 0,
      (x) => at(x - 1, 0),
      (x) => at(x, 1),
      (x) => (at(x - 1, 0) + at(x, 1)) >> 1,
      (x) => paeth(at(x - 1, 0), at(x, 1), at(x - 1, 1)),
    ]
    const packed = guess.map((g, f) => {
      const row = Buffer.alloc(width + 1)
      row[0] = f
      let cost = 0
      for (let x = 0; x < width; x++) {
        const v = (at(x, 0) - g(x)) & 255
        row[x + 1] = v
        cost += v < 128 ? v : 256 - v
      }
      return { row, cost }
    })
    rows.push(packed.reduce((a, b) => (b.cost < a.cost ? b : a)).row)
  }
  return Buffer.concat([
    Buffer.from('89504e470d0a1a0a', 'hex'),
    chunk('IHDR', head),
    chunk('IDAT', deflateSync(Buffer.concat(rows), { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ])
}

const file = `${site}/src/assets/glyphs.png`
writeFileSync(file, png(CW * COLUMNS, CH * ROWS, sheet))
console.log('glyphs.png', readFileSync(file).length)
