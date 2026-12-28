import { readFileSync } from 'node:fs'
import { expect, test } from 'vitest'
import { downloads, facts } from '../src/facts'
import { release } from '../src/release'
import { downloadFor, description } from '../src/download'

const cargo = readFileSync(new URL('../../crates/app/Cargo.toml', import.meta.url), 'utf8')

test('the site offers the version the app is at', () => {
  const version = /^version = "([^"]+)"/m.exec(cargo)![1]!
  const prefix = `https://github.com/jmanoj0905/cpp-tutor/releases/download/v${version}/cpp-tutor-${version}-`
  expect(release.length).toBeGreaterThan(0)
  expect(new Set(release.map((f) => f.url)).size).toBe(release.length)
  for (const file of release) {
    const arch = file.chip === 'ARM' ? 'arm64' : 'x64'
    const names = {
      'Mac': ['arm64.dmg'],
      'Windows': [`windows-${arch}-setup.exe`],
      'Linux': [`linux-${arch}.deb`, `linux-${arch}.AppImage`],
    }
    expect(file.system === 'Mac' ? ['Apple silicon'] : ['ARM', 'x64']).toContain(file.chip)
    expect(names[file.system as keyof typeof names].map((name) => prefix + name)).toContain(file.url)
    expect(Number.isSafeInteger(file.bytes)).toBe(true)
    expect(file.bytes).toBeGreaterThanOrEqual(0)
  }
})

const files = downloads('1.2.3')

test('the chip is shown even before sizes are known', () => {
  expect(description({ chip: 'x64', bytes: 0 })).toBe('x64')
  expect(description({ chip: 'ARM', bytes: 1234567 })).toBe('1.2 MB, ARM')
})

test('a desktop gets its own download, with x64 as the default', async () => {
  for (const [userAgent, system] of [['Windows NT 10.0', 'Windows'], ['X11; Linux', 'Linux'], ['Macintosh', 'Mac']]) {
    const match = await downloadFor({ userAgent }, files)
    expect(match).toEqual(files.find((f) => f.system === system && f.chip === (system === 'Mac' ? 'Apple silicon' : 'x64')))
  }
})

test('ask for architecture and fall back if the browser refuses', async () => {
  const userAgent = 'Windows NT 10.0'
  let asked: string[] = []
  const arm = {
    async getHighEntropyValues(keys: string[]) {
      asked = keys
      return { architecture: 'arm' }
    },
  }
  const denied = { getHighEntropyValues: () => Promise.reject(Error()) }
  for (const [userAgentData, chip] of [[arm, 'ARM'], [denied, 'x64']] as const) {
    expect(await downloadFor({ userAgent, userAgentData }, files)).toEqual(files.find((f) => f.system === 'Windows' && f.chip === chip))
  }
  expect(asked).toEqual(['architecture'])
})

test('a missing format falls back only to the same chip and system', async () => {
  const linux = files.filter((f) => f.url.endsWith('.AppImage') && f.chip === 'ARM')
  expect(await downloadFor({ userAgent: 'Linux aarch64' }, linux)).toBe(linux[0])
  expect(await downloadFor({ userAgent: 'Linux' }, linux)).toBeUndefined()
})

test('phones, tablets and unknown systems keep the release link', async () => {
  for (const userAgent of ['Linux; Android', 'iPhone like Mac OS X', 'Macintosh', 'CrOS', 'unknown']) {
    expect(await downloadFor({ userAgent, maxTouchPoints: 5 }, files)).toBeUndefined()
  }
})

test('the maker is a name and three links', () => {
  expect(facts.maker.name).toBe('Manoj J')
  expect(facts.maker.links.map((l) => l.label)).toEqual(['Portfolio', 'GitHub', 'LinkedIn'])
})

test('no phone number and no email address', () => {
  const all = JSON.stringify(facts)
  expect(all).not.toMatch(/@/)
  expect(all).not.toMatch(/\d{10}/)
})
