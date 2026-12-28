import { readFileSync } from 'node:fs'
import { expect, test } from 'vitest'
import { facts } from '../src/facts'

const cargo = readFileSync(new URL('../../crates/app/Cargo.toml', import.meta.url), 'utf8')

test('the site offers the version the app is at', () => {
  const version = /^version = "([^"]+)"/m.exec(cargo)![1]!
  expect(facts.version).toBe(version)
  expect(facts.dmgUrl).toBe(
    `https://github.com/jmanoj0905/cpp-tutor/releases/download/v${version}/cpp-tutor-${version}-arm64.dmg`,
  )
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
