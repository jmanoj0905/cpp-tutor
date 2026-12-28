import { readFileSync } from 'node:fs'
import { downloads } from './facts.ts'

const cargo = readFileSync(new URL('../../crates/app/Cargo.toml', import.meta.url), 'utf8')
export const version = /^version = "([^"]+)"/m.exec(cargo)![1]!
export const release = downloads(version)
