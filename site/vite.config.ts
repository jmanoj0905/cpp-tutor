import { readFileSync } from 'node:fs'
import { defineConfig } from 'vitest/config'

// The site offers the version the app in this repository is at.
const cargo = readFileSync(new URL('../crates/app/Cargo.toml', import.meta.url), 'utf8')
const version = /^version = "([^"]+)"/m.exec(cargo)![1]!

export default defineConfig({
  base: './',
  define: { __APP_VERSION__: JSON.stringify(version) },
  build: { assetsInlineLimit: 0, modulePreload: { polyfill: false } },
  test: { environment: 'node', include: ['tests/**/*.test.ts'] },
})
