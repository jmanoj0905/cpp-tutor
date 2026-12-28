import type { downloads } from './facts'

type Browser = {
  userAgent: string
  maxTouchPoints?: number
  userAgentData?: {
    getHighEntropyValues?(keys: string[]): Promise<{ architecture?: string }>
  }
}

export async function downloadFor(browser: Browser, files: ReturnType<typeof downloads>) {
  const { userAgent: ua, maxTouchPoints = 0 } = browser
  if (/Android|Mobile|iPhone|iPad|iPod|CrOS/i.test(ua)) return
  const system = /Windows NT/.test(ua) ? 'Windows' : /Linux/.test(ua) ? 'Linux'
    : /Mac/.test(ua) && maxTouchPoints < 2 ? 'Mac' : undefined
  if (!system) return
  if (system === 'Mac') return files.find((file) => file.system === system)

  let architecture
  try {
    architecture = (await browser.userAgentData?.getHighEntropyValues?.(['architecture']))?.architecture
  } catch {
    // The browser may withhold the chip.
  }
  const chip = /arm|aarch64/i.test(architecture || ua) ? 'ARM' : 'x64'
  return files.find((file) => file.system === system && file.chip === chip)
}

export function description({ chip, bytes }: { chip: string; bytes: number }) {
  return bytes ? `${(bytes / 1e6).toFixed(1)} MB, ${chip}` : chip
}
