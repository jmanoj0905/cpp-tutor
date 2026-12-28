/**
 * Puts the site at cpp-tutor.jmanoj.pages.dev.
 *
 *     node tools/publish.mjs       builds and checks it, and says what it would run
 *     node tools/publish.mjs --go  runs it too
 *
 * That address is a branch of the portfolio's own Cloudflare project. The same
 * command without the branch would replace the portfolio, so there is no way to
 * ask for another branch or project here.
 */

import { spawnSync } from 'node:child_process'
import { readdirSync, statSync } from 'node:fs'
import { join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

const PROJECT = 'jmanoj'
const BRANCH = 'cpp-tutor'
export const ADDRESS = `https://${BRANCH}.${PROJECT}.pages.dev`

/** What the page asks for by name, so that no build notices when it is missing. */
export const NEEDED = [
  ...['index.html', '404.html', '_headers', 'robots.txt', 'share.jpg', 'favicon.svg', 'apple-touch-icon.png', 'stills/app.webp'],
  ...['wide', 'tall'].flatMap((cut) => [`film/${cut}.mp4`, `film/${cut}-av1.mp4`, `film/${cut}.webp`]),
]
/** Cloudflare Pages takes no larger file. */
const LARGEST = 25 * 2 ** 20

/**
 * `run(...command)`: its output, or it throws.
 * `built()`: the name and size of every file in dist.
 * `size(url)`: of what is there, or null.
 */
export async function publish({ go, facts, run, built, size }) {
  const changed = run('git', 'status', '--porcelain', '-uall', '--', '.', '../crates/app/Cargo.toml')
  if (changed) throw new Error(`Commit this first:\n${changed}`)
  run('npm', 'run', 'build')

  const files = built()
  const missing = NEEDED.filter((name) => !files.get(name))
  if (missing.length) throw new Error(`Not in the build: ${missing.join(', ')}`)
  const large = [...files].filter(([, bytes]) => bytes > LARGEST)
  if (large.length) throw new Error(`Too large for Cloudflare Pages: ${large.map(([name]) => name).join(', ')}`)

  const bytes = await size(facts.dmgUrl)
  if (bytes == null) throw new Error(`The page offers a download that is not there: ${facts.dmgUrl}`)
  if (bytes !== facts.dmgBytes) throw new Error(`The download has ${bytes} bytes. src/facts.ts says ${facts.dmgBytes}.`)

  const commit = run('git', 'rev-parse', 'HEAD')
  const command = ['npx', '--yes', 'wrangler@4', 'pages', 'deploy', 'dist', '--project-name', PROJECT, '--branch', BRANCH, '--commit-hash', commit, '--commit-dirty=false']
  if (go) run(...command)
  return command.join(' ')
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2)
  if (args.some((a) => a !== '--go')) {
    console.error('This takes nothing but --go.')
    process.exit(1)
  }
  const site = fileURLToPath(new URL('..', import.meta.url))
  const { createServer } = await import('vite')
  const vite = await createServer({ root: site, logLevel: 'error', server: { middlewareMode: true, hmr: false, watch: null } })
  const { facts } = await vite.ssrLoadModule('/src/facts.ts')
  await vite.close()
  try {
    const command = await publish({
      go: args.includes('--go'),
      facts,
      run(name, ...rest) {
        const { status, stdout } = spawnSync(name, rest, { cwd: site, encoding: 'utf8', stdio: ['inherit', name === 'git' ? 'pipe' : 'inherit', 'inherit'] })
        if (status !== 0) throw new Error(`${name} ${rest.join(' ')} failed.`)
        return stdout?.trimEnd() ?? ''
      },
      built() {
        const dist = join(site, 'dist')
        const all = readdirSync(dist, { recursive: true, withFileTypes: true }).filter((e) => e.isFile())
        return new Map(all.map((e) => join(e.parentPath, e.name)).map((path) => [relative(dist, path), statSync(path).size]))
      },
      async size(url) {
        const answer = await fetch(url, { method: 'HEAD' })
        return answer.ok ? +answer.headers.get('content-length') : null
      },
    })
    console.log(args.includes('--go') ? `It is at ${ADDRESS}` : `All is ready. With --go it runs:\n  ${command}`)
  } catch (e) {
    console.error(e.message)
    process.exit(1)
  }
}
