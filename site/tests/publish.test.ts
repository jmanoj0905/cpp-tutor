import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { beforeEach, expect, test } from 'vitest'
// @ts-expect-error: the tools are plain JavaScript
import { ADDRESS, NEEDED, publish } from '../tools/publish.mjs'

let ran: string[][]
beforeEach(() => (ran = []))
const run = (...command: string[]) => {
  ran.push(command)
  return command.includes('rev-parse') ? 'abc123' : ''
}
const attempt = (over = {}): Promise<string> =>
  publish({
    go: true,
    downloads: [{ url: 'a.dmg', bytes: 9 }, { url: 'b.exe', bytes: 9 }],
    run,
    built: () => new Map(NEEDED.map((name: string) => [name, 1000])),
    pages: () => '',
    size: async () => 9,
    ...over,
  })
const sent = () => ran.filter((command) => command.includes('deploy'))

test('it goes to its own branch, never to the portfolio', async () => {
  await attempt()
  expect(sent()).toEqual([
    ['npx', '--yes', 'wrangler@4', 'pages', 'deploy', 'dist', '--project-name', 'jmanoj', '--branch', 'cpp-tutor', '--commit-hash', 'abc123', '--commit-dirty=false'],
  ])
  expect(ADDRESS).toBe('https://cpp-tutor.jmanoj.pages.dev')
  const page = readFileSync(new URL('../index.html', import.meta.url), 'utf8')
  expect(page).toContain(`<link rel="canonical" href="${ADDRESS}/" />`)
})

test('without --go it says what it would do', async () => {
  expect(await attempt({ go: false })).toContain('--project-name jmanoj --branch cpp-tutor')
  expect(sent()).toEqual([])
})

test('what is not committed is not published', async () => {
  const dirty = (...command: string[]) => run(...command) || (command.includes('status') ? ' M index.html' : '')
  await expect(attempt({ run: dirty })).rejects.toThrow('index.html')
  expect(ran.map((c) => c[0])).toEqual(['git'])
})

test('a build that fails is not published', async () => {
  const failing = (...command: string[]) => {
    if (command.includes('build')) throw new Error('no build')
    return run(...command)
  }
  await expect(attempt({ run: failing })).rejects.toThrow('no build')
  expect(sent()).toEqual([])
})

test('the tests come before the build, and the film is checked on it, before anything is sent', async () => {
  await attempt()
  const [status, tests, build, film, commit, deploy] = ran.map((command) => command.join(' '))
  expect([status, tests, build, film]).toEqual([expect.stringContaining('git status'), 'npm test', 'npm run build', 'node tools/check.mjs film,'])
  expect([commit, deploy]).toEqual([expect.stringContaining('rev-parse'), expect.stringContaining('deploy')])
  for (const step of ['npm test', 'npm run build', 'node tools/check.mjs film,']) {
    ran = []
    const failing = (...command: string[]) => {
      if (command.join(' ') === step) throw new Error(`${step} failed`)
      return run(...command)
    }
    await expect(attempt({ run: failing })).rejects.toThrow(`${step} failed`)
    expect(sent()).toEqual([])
  }
})

test('whatever the pages name is there', async () => {
  const pages = () => `<img src="/stills/int-wide.webp" /><source srcset="/stills/int-tall.webp" /><a href="/#try"></a><a href="https://github.com/x"></a>
    <link href="/icon-48.png" /><meta content="${ADDRESS}/share.jpg" /><link rel="canonical" href="${ADDRESS}/" />`
  await expect(attempt({ pages })).rejects.toThrow('Not in the build: stills/int-wide.webp, stills/int-tall.webp, icon-48.png, share.jpg')
  const all = [...NEEDED, 'stills/int-wide.webp', 'stills/int-tall.webp', 'icon-48.png', 'share.jpg']
  await attempt({ pages, built: () => new Map(all.map((name) => [name, 1000])) })
  expect(sent().length).toBe(1)
})

test('every file the page needs is there, and small enough', async () => {
  for (const name of ['film/wide.mp4', 'film/tall-av1.mp4', 'film/tall.webp', '_headers', 'robots.txt']) {
    const without = new Map(NEEDED.filter((n: string) => n !== name).map((n: string) => [n, 1000]))
    await expect(attempt({ built: () => without })).rejects.toThrow(name)
  }
  const large = new Map([...NEEDED.map((n: string) => [n, 1000]), ['film/new.mp4', 26 * 2 ** 20]] as [string, number][])
  await expect(attempt({ built: () => large })).rejects.toThrow('film/new.mp4')
  expect(sent()).toEqual([])
})

test('the download the page offers is there, and as large as it says', async () => {
  await expect(attempt({ size: async () => null })).rejects.toThrow('a.dmg')
  await expect(attempt({ size: async () => 10 })).rejects.toThrow('10')
  for (const bytes of [null, 10]) {
    await expect(attempt({ size: async (url: string) => url === 'a.dmg' ? 9 : bytes })).rejects.toThrow('b.exe')
  }
  await expect(attempt({ downloads: [{ url: 'c.deb', bytes: 0 }], size: async () => 0 })).rejects.toThrow('c.deb')
  expect(sent()).toEqual([])
})

test('nothing else can be asked of it', () => {
  const tool = fileURLToPath(new URL('../tools/publish.mjs', import.meta.url))
  for (const args of [['--go', '--branch', 'main'], ['--project-name', 'cpp-tutor'], ['main']]) {
    const { status, stderr, stdout } = spawnSync(process.execPath, [tool, ...args], { encoding: 'utf8' })
    expect([status, stdout]).toEqual([1, ''])
    expect(stderr).toContain('--go')
  }
})

test('a program that is not there stops it', () => {
  const tool = fileURLToPath(new URL('../tools/publish.mjs', import.meta.url))
  const { status, stderr, stdout } = spawnSync(process.execPath, [tool], { encoding: 'utf8', env: { ...process.env, PATH: '/nowhere' } })
  expect([status, stdout]).toEqual([1, ''])
  expect(stderr).toContain('git status')
})
