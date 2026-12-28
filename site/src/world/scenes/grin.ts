/** Beat 17: the last ink tiles leave the field and stand up as the logo. */

import { type V3, aboutX, hash, lerp } from '../../gl/math'
import { type Shot, frameShot } from '../camera'
import { INK } from '../cast'
import { ease, seg } from '../clock'
import type { Cut } from '../landing'
import type { Part } from '../part'
import { type TileSpec, TOP } from '../state'

/** The logo's own units to a tile. */
const UNITS = 40

/** The logo in tiles: the middle of each, in the logo's own units, from its
 * top left. The path in index.html is two pluses and an open ring. */
export const GRIN: [number, number][] = []
for (let y = 124; y < 900; y += UNITS)
  for (let x = 172; x < 860; x += UNITS) {
    const eye = (left: number) => {
      const [dx, dy] = [Math.abs(x - left), Math.abs(y - 224)]
      return (dx < 44 && dy < 120) || (dx < 120 && dy < 44)
    }
    const [dx, dy] = [x - 512, y - 560]
    const r = Math.hypot(dx, dy)
    if (eye(352) || eye(672) || (r > 176 && r < 324 && dy > -Math.abs(dx) * 0.4453 - 1)) GRIN.push([x, y])
  }
const LAST = GRIN.at(-1)![1]

/** Below the lowest tile, on the ground. */
export const GRIN_AT: [number, number] = [47.5, -300]
const ABOVE = 3

export function grin(u: number): Part {
  const [x, z] = GRIN_AT
  const tiles: TileSpec[] = []
  if (u > 16.45)
    GRIN.forEach(([gx, gy], n) => {
      // Flat in the field, its top furthest away. Then it swings up, some
      // tiles ahead of the others.
      const high = (LAST - gy) / UNITS
      const late = hash(n, 5) * 0.09 + high * 0.003
      const way = ease.inOut(seg(u, 16.64 + late, 16.84 + late))
      const angle = (Math.PI / 2) * way
      const spread = Math.sin(Math.PI * way)
      tiles.push({
        at: [
          x + (gx - 512) / UNITS,
          high * Math.sin(angle) + ABOVE * way + spread * (hash(n, 6) * 3),
          z - high * Math.cos(angle) + spread * (hash(n, 7) - 0.3) * 5,
        ],
        turn: aboutX(angle + (hash(n, 8) > 0.5 ? 2 : 0) * Math.PI * way),
        half: [0.475, TOP, 0.475],
        up: INK,
        // The field closes under it once it is off the ground.
        cell: way > 0 ? undefined : [Math.round(x + (gx - 512) / UNITS), z - high, 1],
      })
    })
  return { tiles, threads: [], calm: [[x, z - 9, 20]] }
}

export function grinShot(cut: Cut, aspect: number): Shot {
  const [x, z] = GRIN_AT
  const top = (LAST - 124) / UNITS + ABOVE
  const box: [V3, V3] = [[x - 8.1, ABOVE - 0.5, z - 0.35], [x + 8.1, top + 0.5, z + 0.35]]
  return cut === 'wide'
    ? frameShot({ box, rect: [0.56, 0.15, 0.95, 0.86], yaw: 0.26, pitch: 0.12, fov: 28, lens: 0.03 }, aspect)
    : frameShot({ box, rect: [0.22, 0.6, 0.78, 0.95], yaw: 0.2, pitch: 0.12, fov: 30, lens: 0.03 }, aspect)
}

export const grinLit = (): { at: V3; size: number } => ({ at: [GRIN_AT[0], lerp(0, 10, 0.5), GRIN_AT[1]], size: 17 })
