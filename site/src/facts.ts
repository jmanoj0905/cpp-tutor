/** Everything the page says about the product that is not a recording. */

declare const __APP_VERSION__: string // vite.config.ts reads crates/app/Cargo.toml
const version = __APP_VERSION__
const repoUrl = 'https://github.com/jmanoj0905/cpp-tutor'

export const facts = {
  version,
  repoUrl,
  releaseUrl: `${repoUrl}/releases/latest`,
  dmgUrl: `${repoUrl}/releases/download/v${version}/cpp-tutor-${version}-arm64.dmg`,
  dmgBytes: 9_097_006,
  /** Oldest macOS the app runs on. */
  macos: 13,
  /** What a run may be: crates/engine `Limits::raised`. */
  steps: 200_000,
  instructions: 3_000_000,
  /** The recorder image the first launch downloads, on disk. */
  recorderMb: 660,
  maker: {
    name: 'Manoj J',
    links: [
      { label: 'Portfolio', url: 'https://jmanoj.pages.dev' },
      { label: 'GitHub', url: 'https://github.com/jmanoj0905' },
      { label: 'LinkedIn', url: 'https://www.linkedin.com/in/manoj-j0905' },
    ],
  },
} as const
