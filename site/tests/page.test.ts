import { readFileSync } from 'node:fs'
import { describe, expect, test } from 'vitest'
import { TALL } from '../src/page/film'
import { CUTS, cutFor } from '../src/world/landing'
import { BEATS } from '../src/world/story'

const read = (path: string) => readFileSync(new URL(`../${path}`, import.meta.url))
const html = read('index.html').toString()
const css = read('src/styles/page.css').toString()

describe('the film and the live picture fill the screen alike', () => {
  test('held at the same place', () => {
    const places = [...css.matchAll(/\.world video \{[^}]*?object-position: (\d+)% (\d+)%/g)].map((m) => [+m[1]! / 100, +m[2]! / 100])
    expect(places).toEqual([CUTS.wide.place, CUTS.tall.place])
  })
  test('tall at the same shapes', () => {
    expect(TALL).toBe('(max-aspect-ratio: 1099/1000)')
    expect([cutFor(1.099), cutFor(1.0995), cutFor(1.1)]).toEqual(['tall', 'wide', 'wide'])
    for (const m of css.matchAll(/max-aspect-ratio: ([\d/]+)/g)) expect(m[1]).toBe('1099/1000')
    for (const m of html.matchAll(/<source media="([^"]+)"/g)) expect(m[1]).toBe(TALL)
  })
})

/** Width and height, from the head of the file. */
function size(path: string): [number, number] {
  const b = read(path)
  if (b.readUInt32BE(0) === 0x89504e47) return [b.readUInt32BE(16), b.readUInt32BE(20)]
  let at = 2
  // A JPEG says it in its first frame header.
  while (b[at + 1]! < 0xc0 || b[at + 1]! > 0xc3) at += 2 + b.readUInt16BE(at + 2)
  return [b.readUInt16BE(at + 7), b.readUInt16BE(at + 5)]
}
const meta = (name: string) => new RegExp(`<meta\\s+(?:name|property)="${name}"\\s+content="([^"]+)"`).exec(html)?.[1]
const HOME = 'https://cpp-tutor.jmanoj.pages.dev/'

describe('shared, the page', () => {
  test('has a picture that every site takes', () => {
    expect(meta('og:image')).toBe(`${HOME}share.jpg`)
    expect(size('public/share.jpg')).toEqual([1200, 630])
    expect([meta('og:image:width'), meta('og:image:height')]).toEqual(['1200', '630'])
    expect(read('public/share.jpg').length).toBeLessThan(300_000)
    expect(meta('og:image:alt')).toBeTruthy()
    expect(meta('twitter:card')).toBe('summary_large_image')
  })
  test('says what it is, short enough to be shown whole', () => {
    expect(meta('og:url')).toBe(HOME)
    expect(html).toContain(`<link rel="canonical" href="${HOME}"`)
    expect(meta('og:title')!.length).toBeLessThan(60)
    expect(meta('description')!.length).toBeLessThan(160)
    expect(meta('og:description')).toBe(meta('description'))
  })
  test('has icons', () => {
    expect(size('public/icon-48.png')).toEqual([48, 48])
    expect(size('public/apple-touch-icon.png')).toEqual([180, 180])
    for (const m of html.matchAll(/<link rel="(?:icon|apple-touch-icon)" href="\/([^"]+)"/g)) expect(read(`public/${m[1]}`).length).toBeGreaterThan(100)
  })
})

test('every beat but the player has its two pictures', () => {
  for (const beat of BEATS) {
    const both = [`/stills/${beat}-tall.webp`, `/stills/${beat}-wide.webp`]
    for (const file of both) {
      expect(html.includes(`"${file}"`), file).toBe(beat !== 'try')
      if (beat !== 'try') expect(read(`public${file}`).length).toBeGreaterThan(20_000)
    }
  }
})
