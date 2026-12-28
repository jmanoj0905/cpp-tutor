/** Everything the page says about the product that is not a recording. */

const repoUrl = 'https://github.com/jmanoj0905/cpp-tutor'

// Release sizes in bytes. Zero blocks publishing. Remove a row to omit a build.
// The first format for each system and chip is the one on the button.
const builds = [
  { system: 'Windows', chip: 'x64', suffix: 'windows-x64-setup.exe', bytes: 0 },
  { system: 'Windows', chip: 'ARM', suffix: 'windows-arm64-setup.exe', bytes: 0 },
  { system: 'Linux', chip: 'x64', suffix: 'linux-x64.deb', bytes: 0 },
  { system: 'Linux', chip: 'x64', suffix: 'linux-x64.AppImage', bytes: 0 },
  { system: 'Linux', chip: 'ARM', suffix: 'linux-arm64.deb', bytes: 0 },
  { system: 'Linux', chip: 'ARM', suffix: 'linux-arm64.AppImage', bytes: 0 },
  { system: 'Mac', chip: 'Apple silicon', suffix: 'arm64.dmg', bytes: 0 },
]

export function downloads(version: string) {
  const prefix = `${repoUrl}/releases/download/v${version}/cpp-tutor-${version}-`
  return builds.map(({ suffix, ...build }) => ({ ...build, url: prefix + suffix }))
}

export const facts = {
  repoUrl,
  releaseUrl: `${repoUrl}/releases/latest`,
  /** Oldest macOS the app runs on. */
  macos: 13,
  /** What a run may be: crates/engine `Limits::raised`. */
  steps: 200_000,
  instructions: 3_000_000,
  /** The recorder image the first launch downloads, on disk. */
  recorderMb: 650,
  maker: {
    name: 'Manoj J',
    links: [
      { label: 'Portfolio', url: 'https://jmanoj.pages.dev' },
      { label: 'GitHub', url: 'https://github.com/jmanoj0905' },
      { label: 'LinkedIn', url: 'https://www.linkedin.com/in/manoj-j0905' },
    ],
  },
} as const
