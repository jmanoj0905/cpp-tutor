import { resolve } from 'node:path'
import { defineConfig } from 'vitest/config'
import { release, version } from './src/release.ts'

// Bake the links into the page so the same builds are offered without script.
const links = release.map(({ system, chip, url }) => {
  const label = system === 'Linux' ? `${chip} ${url.endsWith('.deb') ? '.deb' : 'AppImage'}` : chip
  return `<li><a href="${url}">${system} ${label}</a></li>`
})

export default defineConfig({
  plugins: [{
    name: 'download-links',
    transformIndexHtml(html) {
      return html.replace('<!-- downloads -->', links.join('\n'))
    },
  }],
  input: ['index.html', '404.html'].map((page) => resolve(import.meta.dirname, page)),
  define: { __APP_VERSION__: JSON.stringify(version) },
  build: { assetsInlineLimit: 0, modulePreload: { polyfill: false } },
  // The camera is followed through every frame, and that takes a busy machine a while.
  test: { environment: 'node', include: ['tests/**/*.test.ts'], testTimeout: 30_000 },
})
