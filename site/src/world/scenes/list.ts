/** Beats 7 to 9: a linked list as it lies in memory, as one draws it, and
 * turned round. */

import { type V3, lerp, mix3 } from '../../gl/math'
import { type Shot, frameShot } from '../camera'
import { INK, PALE, RAISED, piece, thread } from '../cast'
import { ease, seg } from '../clock'
import type { Cut } from '../landing'
import type { Part } from '../part'
import { type Bump, TOP, type TileSpec } from '../state'

/** As recorded; `tests/story.test.ts` compares it with the recording. */
export const LIST = {
  values: ['1', '2', '3', '4'],
  nodes: ['0x4e53080', '0x4e530d0', '0x4e53120', '0x4e53170'],
  next: ['0x4e53088', '0x4e530d8', '0x4e53128', '0x4e53178'],
  /** Tiles from one node to the next: 80 bytes. */
  apart: 20,
} as const

/** The first tile of the first node. */
export const LIST_AT: [number, number] = [34, -40]
/** A node is an int, four bytes of padding and a pointer. */
const WIDTH = 4

/** Where node `n` goes to be drawn as a list: beside the last one, or below. */
const lined = (n: number, cut: Cut): [number, number] => (cut === 'wide' ? [LIST_AT[0] + n * 5, LIST_AT[1]] : [LIST_AT[0], LIST_AT[1] + n * 3])

export function list(u: number, cut: Cut, field: V3): Part {
  const tiles: TileSpec[] = []
  const bumps: Bump[] = []
  const calm: V3[] = []
  // Each node's first tile, and how high the node flies.
  const stand: V3[] = []

  LIST.nodes.forEach((address, n) => {
    const rise = ease.out(seg(u, 6.52 + n * 0.06, 6.82 + n * 0.06))
    const way = seg(u, 7.3 + n * 0.05, 7.74 + n * 0.05)
    const [from, to] = [[LIST_AT[0] + n * LIST.apart, LIST_AT[1]] as const, lined(n, cut)]
    const flies = way > 0 && way < 1 && (from[0] !== to[0] || from[1] !== to[1])
    // Up, across and down again.
    const over = ease.inOut(seg(way, 0.12, 0.88))
    const [x, z] = [lerp(from[0], to[0], over), lerp(from[1], to[1], over)]
    const y = flies ? 2.4 * ease.inOut(seg(way, 0, 0.34)) * (1 - ease.inOut(seg(way, 0.66, 1))) : 0
    stand.push([x, y, z])
    if (rise <= 0) return

    // The gap a node leaves is filled from below, and opens where it lands.
    if (flies) {
      const gap = way < 0.5 ? 1 - seg(way, 0.08, 0.26) : seg(way, 0.74, 0.92)
      const [i, k] = way < 0.5 ? from : to
      for (let c = 0; gap > 0 && c < WIDTH; c++) bumps.push({ x: i + c, z: k, radius: 0.55, height: -1.1 * gap })
    }
    // Turning the list round: this node's arrow lets go, or changes sides.
    const turned = n === 0 ? ease.inOut(seg(u, 8.46, 8.62)) : n === 3 ? ease.inOut(seg(u, 8.8, 8.94)) : 0
    const parts = [
      piece(x, z, { field, rise, up: LIST.values[n], front: address }),
      piece(x + 1, z, { field, rise: rise * 0.42, color: mix3(field, [1, 1, 1], 0.35) }),
      piece(x + 2, z, {
        field, rise, wide: 2, color: INK, ink: PALE, turned, front: LIST.next[n],
        up: n === 3 ? 'null' : 'next',
        under: n === 0 ? 'null' : 'next',
      }),
    ]
    for (const p of parts) {
      p.at[1] += y
      if (flies) p.cell = undefined
      tiles.push(p)
    }
    calm.push([x + 1.5, z, 3.6])
  })

  // From a node's pointer to the first tile of the node it holds.
  const start = (n: number): V3 => [stand[n]![0] + 2.5, stand[n]![1] + RAISED + TOP - 0.02, stand[n]![2]]
  const end = (n: number, from: V3): V3 => {
    const [x, y, z] = stand[n]!
    const [dx, dz] = [x - from[0], z - from[2]]
    const k = 0.34 / Math.max(Math.abs(dx), Math.abs(dz), 1e-3)
    return [x - dx * k, y + RAISED + TOP, z - dz * k]
  }
  const threads = LIST.nodes.flatMap((_, n) => {
    const a = start(n)
    const [before, after] = [n > 0 ? end(n - 1, a) : null, n < 3 ? end(n + 1, a) : null]
    // Node 1 lets go, 2 and 3 swing over, 4 takes hold.
    const swing = ease.inOut(seg(u, 8.4 + n * 0.12, 8.58 + n * 0.12))
    const grown = ease.inOut(seg(u, 6.66 + n * 0.07, 6.84 + n * 0.07))
    const to = !before ? grown * (1 - swing) : !after ? swing : grown
    if (to <= 0) return []
    let b = (before && (!after || swing >= 1) ? before : after)!
    if (before && after && swing > 0 && swing < 1) {
      b = mix3(after, before, swing)
      b[1] += Math.sin(Math.PI * swing) * 2.6
    }
    const far = Math.hypot(b[0] - a[0], b[2] - a[2])
    // High enough to be seen from the end of the row, low enough to leave the
    // writing alone where the nodes stand close.
    const height = lerp(cut === 'wide' ? 0.34 * far + 0.75 : 1.15, 1.4 + 0.17 * far, seg(far, 4, 8))
    return [thread(a, b, { to, thick: 0.034 + 0.0015 * Math.min(far, 18), height })]
  })
  return { tiles, threads, calm, bumps }
}

export function listShots(cut: Cut, aspect: number): Shot[] {
  const [x, z] = LIST_AT
  const wide = cut === 'wide'
  const [lx, lz] = lined(3, cut)
  const box: [V3, V3] = [[x - 0.6, 0, z - 0.6], [lx + WIDTH - 0.4, wide ? 2.6 : 1.4, lz + 0.6]]
  return wide
    ? [
        frameShot({ box: [[x - 0.6, 0, z - 0.6], [x + LIST.apart + 6, 3, z + 0.6]], rect: [0.2, 0.42, 0.8, 0.95], yaw: -1.16, pitch: 0.2, fov: 30, lens: 0.05 }, aspect),
        frameShot({ box, rect: [0.05, 0.44, 0.95, 0.95], yaw: -0.5, pitch: 0.36, fov: 28, lens: 0.05 }, aspect),
        frameShot({ box, rect: [0.05, 0.46, 0.95, 0.95], yaw: 0.3, pitch: 0.38, fov: 28, lens: 0.05 }, aspect),
      ]
    : [
        // Up the screen, from right behind the first: all four are in it.
        frameShot({ box: [[x - 0.6, 0, z - 0.6], [x + LIST.apart + 6, 2.6, z + 0.6]], rect: [0.12, 0.46, 0.78, 0.95], yaw: -1.36, pitch: 0.38, fov: 56, lens: 0.04 }, aspect),
        frameShot({ box, rect: [0.08, 0.44, 0.92, 0.96], yaw: 0.26, pitch: 0.5, fov: 30, lens: 0.05 }, aspect),
        frameShot({ box, rect: [0.08, 0.44, 0.92, 0.96], yaw: -0.16, pitch: 0.52, fov: 30, lens: 0.05 }, aspect),
      ]
}
