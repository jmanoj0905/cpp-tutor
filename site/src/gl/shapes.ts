/** Meshes that shaders give their size: a rounded box and a tube. */

import type { Mesh } from './gl'

/**
 * A rounded box as corners and normals. Vertex = corner * (half - r) + normal * r,
 * so one mesh serves every size without stretching its edges.
 */
export function roundedBox(segments: number, faces = [0, 1, 2, 3, 4, 5]): Mesh {
  const data: number[] = []
  const index: number[] = []
  const n = segments + 1
  // Along one side of a face: the first corner's arc, then the second's.
  const side = Array.from({ length: n * 2 }, (_, i) => {
    const a = i < n ? (n - 1 - i) / segments : (i - n) / segments
    return { sign: i < n ? -1 : 1, slope: Math.tan((a * Math.PI) / 4) }
  })
  // Across, up the side, out of it, and which way out: top, bottom, front,
  // back, right, left.
  const axes: [number, number, number, number][] = [
    [0, 2, 1, 1],
    [0, 2, 1, -1],
    [0, 1, 2, 1],
    [0, 1, 2, -1],
    [2, 1, 0, 1],
    [2, 1, 0, -1],
  ]
  for (const f of faces) {
    const [u, v, w, s] = axes[f]!
    const base = data.length / 6
    for (const b of side) {
      for (const a of side) {
        const corner = [0, 0, 0]
        const normal = [0, 0, 0]
        corner[u] = a.sign
        corner[v] = b.sign
        corner[w] = s
        const len = Math.hypot(a.slope, b.slope, 1)
        normal[u] = (a.sign * a.slope) / len
        normal[v] = (b.sign * b.slope) / len
        normal[w] = s / len
        data.push(...corner, ...normal)
      }
    }
    // Triangles go round the way that faces out.
    const flip = ((v - u + 3) % 3 === 1 ? 1 : -1) !== s
    const m = n * 2
    for (let j = 0; j < m - 1; j++) {
      for (let i = 0; i < m - 1; i++) {
        const p = base + j * m + i
        const q = [p, p + 1, p + m + 1, p + m]
        if (flip) q.reverse()
        index.push(q[0]!, q[1]!, q[2]!, q[0]!, q[2]!, q[3]!)
      }
    }
  }
  return { data: new Float32Array(data), stride: 6, index: new Uint16Array(index) }
}

/**
 * A tube to bend along a curve: (along 0..1, cos, sin, part). Part 0 is the
 * tube, 1 the back of the arrowhead, 2 its rim, 3 its tip.
 */
export function tube(rings: number, sides: number): Mesh {
  const data: number[] = []
  const index: number[] = []
  const ring = (along: number, part: number) => {
    for (let i = 0; i < sides; i++) {
      const a = (i / sides) * Math.PI * 2
      data.push(along, Math.cos(a), Math.sin(a), part)
    }
  }
  for (let r = 0; r <= rings; r++) ring(r / rings, 0)
  // The head's flat back and its cone do not share normals.
  ring(1, 1)
  ring(1, 2)
  ring(1, 3)
  ring(1, 4)
  const join = (a: number, b: number) => {
    for (let i = 0; i < sides; i++) {
      const j = (i + 1) % sides
      const [p, q, r, s] = [a * sides + i, a * sides + j, b * sides + j, b * sides + i]
      index.push(p, q, r, p, r, s)
    }
  }
  for (let r = 0; r < rings; r++) join(r, r + 1)
  join(rings + 1, rings + 2)
  join(rings + 3, rings + 4)
  return { data: new Float32Array(data), stride: 4, index: new Uint16Array(index) }
}
