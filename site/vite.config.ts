import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { defineConfig } from 'vitest/config'

// The site offers the version the app in this repository is at.
const cargo = readFileSync(new URL('../crates/app/Cargo.toml', import.meta.url), 'utf8')
const version = /^version = "([^"]+)"/m.exec(cargo)![1]!

export default defineConfig({
  input: ['index.html', '404.html'].map((page) => resolve(import.meta.dirname, page)),
  define: { __APP_VERSION__: JSON.stringify(version) },
  build: { assetsInlineLimit: 0, modulePreload: { polyfill: false } },
  // The camera is followed through every frame, and that takes a busy machine a while.
  test: { environment: 'node', include: ['tests/**/*.test.ts'], testTimeout: 30_000 },
})
