/** Draws a world state: live, refined while nothing moves, or film quality. */

import { type GL, Instances, Layers, Program, Target, texture } from '../gl/gl'
import { type Mat4, type V3, add, bezier, cross, frustum, hex, multiply, norm, orthographic, scale, view } from '../gl/math'
import {
  BACKDROP_FRAGMENT, BACKDROP_VERTEX, BLOOM_DOWN_FRAGMENT, BLOOM_UP_FRAGMENT, COPY_FRAGMENT, DEPTH_FRAGMENT,
  FIELD_FRAGMENT, FIELD_VERTEX, FINAL_FRAGMENT, FLOOR_FRAGMENT, FLOOR_VERTEX, HALVE_FRAGMENT, LAYERS, LENS_FRAGMENT,
  MAX_BALLS, MAX_GLOWS, MAX_LINES, MAX_OCCLUDERS, PER_BALL, SCREEN_VERTEX, THREAD_FRAGMENT, THREAD_VERTEX,
  TILE_FRAGMENT, TILE_VERTEX, VOLUME_FRAGMENT,
} from '../gl/shaders'
import { roundedBox, tube } from '../gl/shapes'
import { basis, eye, halfHeight } from '../world/camera'
import { FIELD_FLOATS, Field } from '../world/field'
import { FACES, type Line, type SlabSpec, TOP, type TileSpec, type WorldState } from '../world/state'

export interface Quality {
  /** Multisampling of the live picture. */
  samples: number
  lens: boolean
  bloom: boolean
  shadow: number
  /** Most tiles of the field at once. */
  room: number
  /** Samples of a still picture; 0 never refines. */
  still: number
}
export const FULL: Quality = { samples: 4, lens: true, bloom: true, shadow: 2048, room: 9000, still: 48 }
/** For tools/film.mjs. */
export const BEST: Quality = { ...FULL, shadow: 4096, room: 40000 }
export const LIGHT: Quality = { samples: 4, lens: false, bloom: false, shadow: 1024, room: 5000, still: 0 }

const FRAME_VECTORS = 27 + 8 + MAX_LINES + MAX_BALLS + MAX_GLOWS + MAX_OCCLUDERS
const TILE_FLOATS = 48
const THREAD_FLOATS = 20
const MAX_TILES = 160
const MAX_THREADS = 40
/** One small change of a picture: where in the pixel, on the lens, on the light. */
interface Nudge {
  pixel: [number, number]
  lens: [number, number]
  light: [number, number]
}
const STILL: Nudge = { pixel: [0, 0], lens: [0, 0], light: [0, 0] }

const disc = (a: number, b: number): [number, number] => {
  const r = Math.sqrt(a)
  return [r * Math.cos(b * Math.PI * 2), r * Math.sin(b * Math.PI * 2)]
}
// Steps that spread evenly in seven directions at once, so no two of them
// line up into bands.
const PHI = 1.1127756842787055
const spread = (n: number, d: number): number => (0.5 + n * PHI ** -(d + 1)) % 1
const nudge = (n: number): Nudge => ({
  pixel: [spread(n, 0) - 0.5, spread(n, 1) - 0.5],
  lens: disc(spread(n, 2), spread(n, 3)),
  light: disc(spread(n, 4), spread(n, 5)),
})

export class Renderer {
  readonly gl: GL
  lost = false
  /** Extra things to draw into the scene: the film has a plate. */
  extra: ((s: WorldState) => void) | null = null

  private readonly hdr: number
  private readonly programs: Record<string, Program> = {}
  private readonly frame = new Float32Array(FRAME_VECTORS * 4)
  private readonly frameBuffer: WebGLBuffer
  private readonly empty: WebGLVertexArrayObject
  readonly field: Field
  private readonly near: Instances
  private readonly far: Instances
  private readonly casting: Instances
  private readonly tiles: Instances
  private readonly tileCasting: Instances
  private readonly slab: Instances
  private readonly threads: Instances
  private readonly shadow: Target
  /** The light of the threads over the field. Null when the graphics card
   * cannot draw into one: then every pixel works it out. */
  private readonly volume: Layers | null
  private volumeOld = true
  private readonly tileData = new Float32Array(MAX_TILES * TILE_FLOATS)
  private readonly tileText = new Uint32Array(this.tileData.buffer)
  private readonly threadData = new Float32Array(MAX_THREADS * THREAD_FLOATS)
  private readonly pictures = new Map<string, WebGLTexture>()
  readonly glyphs: WebGLTexture
  private readonly blank: WebGLTexture
  private readonly paper: WebGLTexture
  private tileCount = 0
  private threadCount = 0
  /** Points of glowing threads. */
  private lines = 0

  private width = 1
  private height = 1
  private live_: Target | null = null
  private half: [Target, Target] | null = null
  private blooms: Target[] = []
  private still_: { sum: Target; one: Target; done: number } | null = null

  private readonly project: Mat4 = new Float32Array(16)
  private readonly look: Mat4 = new Float32Array(16)
  private readonly both: Mat4 = new Float32Array(16)
  private readonly sun: Mat4 = new Float32Array(16)

  constructor(
    readonly canvas: HTMLCanvasElement,
    readonly quality: Quality,
    glyphs: TexImageSource,
  ) {
    const gl = canvas.getContext('webgl2', {
      alpha: false, antialias: false, depth: false, stencil: false, powerPreference: 'high-performance',
    })
    if (!gl) throw new Error('no WebGL2')
    this.gl = gl
    canvas.addEventListener('webglcontextlost', this.drop)
    this.hdr = gl.getExtension('EXT_color_buffer_float') || gl.getExtension('EXT_color_buffer_half_float') ? gl.RGBA16F : gl.RGBA8
    gl.getExtension('EXT_float_blend')

    const make = (name: string, v: string, f: string, samplers: string[] = []) => {
      this.programs[name] = new Program(gl, name, v, f, samplers)
    }
    this.volume = this.hdr === gl.RGBA16F ? new Layers(gl, 160, 128, LAYERS) : null
    make('field', FIELD_VERTEX, `${this.volume ? '#define VOLUME\n' : ''}${FIELD_FRAGMENT}`, ['uShadowMap', 'uVolume'])
    if (this.volume) make('volume', SCREEN_VERTEX, VOLUME_FRAGMENT)
    make('tile', TILE_VERTEX, TILE_FRAGMENT, ['uShadowMap', 'uGlyphs'])
    make('thread', THREAD_VERTEX, THREAD_FRAGMENT, ['uShadowMap'])
    make('backdrop', BACKDROP_VERTEX, BACKDROP_FRAGMENT)
    make('floor', FLOOR_VERTEX, FLOOR_FRAGMENT)
    make('fieldDepth', `#define DEPTH\n${FIELD_VERTEX}`, DEPTH_FRAGMENT)
    make('tileDepth', `#define DEPTH\n${TILE_VERTEX}`, DEPTH_FRAGMENT)
    make('threadDepth', `#define DEPTH\n${THREAD_VERTEX}`, DEPTH_FRAGMENT)
    make('final', SCREEN_VERTEX, FINAL_FRAGMENT, ['uSharp', 'uSoft', 'uBloom'])
    make('copy', SCREEN_VERTEX, COPY_FRAGMENT, ['uFrom'])
    make('screen', TILE_VERTEX, `#define SCREEN\n${TILE_FRAGMENT}`, ['uShadowMap', 'uGlyphs', 'uScreenA', 'uScreenB'])
    if (quality.lens) {
      make('halve', SCREEN_VERTEX, HALVE_FRAGMENT, ['uFrom'])
      make('lens', SCREEN_VERTEX, LENS_FRAGMENT, ['uFrom'])
    }
    if (quality.bloom) {
      make('down', SCREEN_VERTEX, BLOOM_DOWN_FRAGMENT, ['uFrom'])
      make('up', SCREEN_VERTEX, BLOOM_UP_FRAGMENT, ['uFrom'])
    }

    this.empty = gl.createVertexArray()!
    this.frameBuffer = gl.createBuffer()!
    gl.bindBuffer(gl.UNIFORM_BUFFER, this.frameBuffer)
    gl.bufferData(gl.UNIFORM_BUFFER, this.frame.byteLength, gl.DYNAMIC_DRAW)

    const field = [{ size: 4 }, { size: 4 }, { size: 4 }]
    const fine = roundedBox(3)
    const plain = roundedBox(1)
    this.field = new Field(quality.room)
    this.near = new Instances(gl, fine, [3, 3], field)
    this.far = new Instances(gl, plain, [3, 3], field)
    this.casting = new Instances(gl, plain, [3, 3], field)
    const tile = [
      ...Array.from({ length: 9 }, () => ({ size: 4 })),
      ...Array.from({ length: 3 }, () => ({ size: 4, integer: true })),
    ]
    const smooth = roundedBox(6)
    this.tiles = new Instances(gl, smooth, [3, 3], tile)
    this.tileCasting = new Instances(gl, plain, [3, 3], tile)
    this.slab = new Instances(gl, smooth, [3, 3], tile)
    this.threads = new Instances(gl, tube(72, 14), [4], Array.from({ length: 5 }, () => ({ size: 4 })))

    this.shadow = new Target(gl, quality.shadow, quality.shadow, { shadow: true })
    this.glyphs = this.upload(glyphs, true)
    const single = (value: number) => {
      const t = gl.createTexture()!
      gl.bindTexture(gl.TEXTURE_2D, t)
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4).fill(value))
      return t
    }
    this.blank = single(0)
    this.paper = single(255)
  }

  private readonly drop = () => (this.lost = true)

  /** Resolves when the drawing programs are compiled, without a hitch. */
  async ready(): Promise<void> {
    const parallel = this.gl.getExtension('KHR_parallel_shader_compile')
    while (!Object.values(this.programs).every((p) => p.ready(parallel))) {
      await new Promise((r) => setTimeout(r, 16))
    }
    for (const p of Object.values(this.programs)) p.use()
  }

  /** Draws `s` in every way there is, too small to see. The driver finishes a
   * program when it first draws, and until then the whole screen stands still. */
  async warm(s: WorldState): Promise<void> {
    const { gl } = this
    this.resize(16, 16)
    this.live(s)
    this.refine(s, 1)
    this.develop(s, 0.5)
    const done = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0)
    gl.flush()
    while (done && !this.lost && gl.clientWaitSync(done, 0, 0) === gl.TIMEOUT_EXPIRED) await new Promise((r) => setTimeout(r, 16))
    gl.deleteSync(done)
  }

  private upload(source: TexImageSource, mips: boolean): WebGLTexture {
    const { gl } = this
    const t = gl.createTexture()!
    gl.bindTexture(gl.TEXTURE_2D, t)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, source)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR)
    if (mips) gl.generateMipmap(gl.TEXTURE_2D)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, mips ? gl.LINEAR_MIPMAP_LINEAR : gl.LINEAR)
    return t
  }

  /** A picture for the slab. sRGB in, linear light when it is read. */
  picture(name: string, source: TexImageSource): void {
    const { gl } = this
    const t = gl.createTexture()!
    gl.bindTexture(gl.TEXTURE_2D, t)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.SRGB8_ALPHA8, gl.RGBA, gl.UNSIGNED_BYTE, source)
    gl.generateMipmap(gl.TEXTURE_2D)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
    const sharp = gl.getExtension('EXT_texture_filter_anisotropic')
    if (sharp) gl.texParameterf(gl.TEXTURE_2D, sharp.TEXTURE_MAX_ANISOTROPY_EXT, 8)
    this.pictures.set(name, t)
  }

  resize(width: number, height: number): void {
    if (width === this.width && height === this.height && this.live_) return
    const { gl, hdr, quality } = this
    this.width = this.canvas.width = Math.max(2, Math.round(width))
    this.height = this.canvas.height = Math.max(2, Math.round(height))
    this.release()
    const [w, h] = [this.width, this.height]
    let samples = quality.samples
    this.live_ = new Target(gl, w, h, { format: hdr, samples, depth: true })
    while (!this.live_.complete() && samples > 0) {
      this.live_.destroy()
      samples = samples > 2 ? 2 : 0
      this.live_ = new Target(gl, w, h, { format: hdr, samples, depth: true })
    }
    const [hw, hh] = [Math.ceil(w / 2), Math.ceil(h / 2)]
    if (quality.lens) this.half = [new Target(gl, hw, hh, { format: hdr }), new Target(gl, hw, hh, { format: hdr })]
    if (quality.bloom) {
      let [bw, bh] = [Math.ceil(w / 4), Math.ceil(h / 4)]
      for (let i = 0; i < 6 && bh > 8; i++) {
        this.blooms.push(new Target(gl, bw, bh, { format: hdr }))
        bw = Math.ceil(bw / 2)
        bh = Math.ceil(bh / 2)
      }
    }
  }

  /** Lets go of everything that is as large as the picture. */
  release(): void {
    this.live_?.destroy()
    this.half?.forEach((t) => t.destroy())
    this.blooms.forEach((t) => t.destroy())
    this.still_?.sum.destroy()
    this.still_?.one.destroy()
    this.live_ = this.half = this.still_ = null
    this.blooms = []
  }

  get aspect(): number {
    return this.width / this.height
  }

  /** What does not change between the samples of one moment. */
  private place(s: WorldState): void {
    const holes = new Map<number, number>()
    for (const t of s.tiles) {
      if (!t.cell) continue
      const [i, k, wide, deep = 1] = t.cell
      for (let n = 0; n < wide * deep; n++) holes.set(Field.key(i + (n % wide), k + Math.floor(n / wide)), t.at[1] + (t.half?.[1] ?? TOP))
    }
    this.volumeOld = true
    this.field.collect(s, s.shot, this.aspect, mist(s)[1] + 1, holes)
    const { near, far, casting } = this.field
    this.near.upload(near.data, near.count * FIELD_FLOATS)
    this.far.upload(far.data, far.count * FIELD_FLOATS)
    this.casting.upload(casting.data, casting.count * FIELD_FLOATS)

    this.tileCount = 0
    for (const t of s.tiles) this.putTile(t, s, holes)
    const tiles = this.tileCount
    this.tiles.upload(this.tileData, tiles * TILE_FLOATS)
    this.tileCasting.upload(this.tileData, tiles * TILE_FLOATS)
    if (s.slab) {
      this.putTile(slabTile(s.slab), s, holes)
      this.slab.upload(this.tileData.subarray(tiles * TILE_FLOATS), TILE_FLOATS)
      this.tileCount--
    }
    const d = this.threadData
    this.threadCount = 0
    for (const t of s.threads.slice(0, MAX_THREADS)) {
      if (t.to <= t.from) continue
      const o = this.threadCount++ * THREAD_FLOATS
      const [a, b, c, e] = t.curve
      d.set([...a, t.thick, ...b, t.from, ...c, t.to, ...e, t.head, ...t.color, t.glow], o)
    }
    this.threads.upload(d, this.threadCount * THREAD_FLOATS)
  }

  private putTile(t: TileSpec, s: WorldState, holes: Map<number, number>): void {
    if (this.tileCount >= MAX_TILES) return
    const d = this.tileData
    const o = this.tileCount++ * TILE_FLOATS
    const half = t.half ?? [0.475, TOP, 0.475]
    const turn = t.turn ?? 0
    const q = typeof turn === 'number' ? [Math.sin(turn / 2), 0, 0, Math.cos(turn / 2)] : turn
    d.set([...t.at, t.glow ?? 0, ...q, ...half, t.round ?? 0.075], o)
    d.set([...t.up, t.coat ?? s.mood.coat, ...(t.down ?? t.up), t.seam ?? -9, ...(t.ink ?? [0, 0, 0]), t.ink ? 1 + (t.shine ?? 0) : 0], o + 12)
    if (t.cell) {
      const [i, k, wide, deep = 1] = t.cell
      const top = (a: number, b: number) => Field.top(s, a, b, holes)
      d.set([top(i - 1, k), top(i + wide, k), top(i, k - 1), top(i, k + deep)], o + 24)
    } else d.set([-9, -9, -9, -9], o + 24)
    const lines: (Line | undefined)[] = [t.top, t.bottom, t.front]
    d.set([...lines.map((l) => l?.em ?? 0), 0, ...lines.map((l) => Math.min(l?.text.length ?? 0, 16)), t.engrave ?? 0.6], o + 28)
    lines.forEach((l, n) => {
      const at = o + 36 + n * 4
      this.tileText.fill(0, at, at + 4)
      for (let i = 0; l && i < Math.min(l.text.length, 16); i++) {
        const c = l.text.charCodeAt(i)
        this.tileText[at + (i >> 2)]! |= (c === 0x2192 ? 127 : c) << (8 * (i & 3))
      }
    })
  }

  /** Fills the shared block: camera, light and everything that glows. */
  private setFrame(s: WorldState, n: Nudge, soft: number, to: Target): void {
    const f = this.frame
    const [wide, high] = to.size
    const { shot, mood } = s
    const hh = halfHeight(shot.fov)
    const hw = hh * this.aspect
    const { right, up, back } = basis(shot)
    const sharp = shot.dist + shot.focus
    const lens = [n.lens[0] * shot.lens, n.lens[1] * shot.lens]
    const from = add(eye(shot), add(scale(right, lens[0]!), scale(up, lens[1]!)))
    const cx = -lens[0]! / sharp - (shot.shift[0] + (n.pixel[0] * 2) / wide) * hw
    const cy = -lens[1]! / sharp - (shot.shift[1] + (n.pixel[1] * 2) / high) * hh
    frustum(this.project, hw, hh, cx, cy, s.near ?? 0.25, 420)
    view(this.look, from, right, up, back)
    f.set(multiply(this.both, this.project, this.look), 0)

    // The light sees a square around what matters. While live it moves in
    // whole texels, so that shadows do not crawl.
    const key = mood.keyDir
    const kx = norm(cross([0, 1, 0], key))
    const ky = cross(key, kx)
    const [east, north] = [n.light[0] * mood.keySize, n.light[1] * mood.keySize]
    const sun = norm(add(key, add(scale(kx, east), scale(ky, north))))
    const lx = norm(cross([0, 1, 0], sun))
    const ly = cross(sun, lx)
    const { at, size } = s.lit
    const texel = (size * 2) / this.quality.shadow
    const snap = (a: V3) => {
      const d = at[0] * a[0] + at[1] * a[1] + at[2] * a[2]
      return Math.round(d / texel) * texel - d
    }
    const centre = add(at, add(scale(lx, snap(lx)), scale(ly, snap(ly))))
    view(this.look, add(centre, scale(sun, 40)), lx, ly, sun)
    orthographic(this.project, size, 1, 80)
    multiply(this.sun, this.project, this.look)
    f.set(this.sun, 16)

    let o = 32
    const put = (v: readonly number[], w: number) => {
      f[o++] = v[0]!
      f[o++] = v[1]!
      f[o++] = v[2]!
      f[o++] = w
    }
    put(from, 0)
    const [sx, sy] = [shot.shift[0] * hw, shot.shift[1] * hh]
    put(scale(right, hw), -back[0])
    put(scale(up, hh), -back[1])
    put([-back[0] - right[0] * sx - up[0] * sy, -back[1] - right[1] * sx - up[1] * sy, -back[2] - right[2] * sx - up[2] * sy], -back[2])
    put(mood.skyLow, mood.exposure)
    put(mood.skyHigh, mood.vignette)
    put([...mist(s), mood.overhead], 0)
    put(s.veil ?? [0, 0, 0], this.width / this.height)
    put(mood.domeLow, 0)
    put(mood.domeHigh, 0)
    put(key, mood.keySoft * soft * (12 / size))
    put(mood.keyColor, mood.keySize)
    put([mood.rough, mood.coat, mood.coatRough], 0)
    put(mood.ground, 0)
    put([shot.lens, sharp, hh], high)
    put(mood.glow, 0)
    put(mood.thread, Math.max(0, ...s.threads.map((t) => t.glow)))

    const counts = o
    o += 4
    for (let i = 0; i < 8; i++) put(FACES[i] ?? [0, 0, 0], 0)

    const lines = o
    const balls = o + MAX_LINES * 4
    let count = 0
    const bright = s.threads.filter((t) => t.glow > 0 && t.to > t.from).slice(0, 4)
    // Each begins with a ball of its own.
    const each = bright.length > 2 ? 8 : 16
    let [x0, x1, z0, z1] = [Infinity, -Infinity, Infinity, -Infinity]
    for (const t of bright) {
      const points = Array.from({ length: each }, (_, i) => bezier(t.curve, t.from + ((t.to - t.from) * i) / (each - 1)))
      points.forEach((p, i) => {
        const next = points[i + 1]
        f.set([...p, next ? t.glow * Math.hypot(next[0] - p[0], next[1] - p[1], next[2] - p[2]) : 0], lines + count++ * 4)
        ;[x0, x1, z0, z1] = [Math.min(x0, p[0]), Math.max(x1, p[0]), Math.min(z0, p[2]), Math.max(z1, p[2])]
      })
      for (let i = 0; i < each; i += PER_BALL) {
        const some = points.slice(i, i + PER_BALL + 1)
        const [a, b] = [some[0]!, some.at(-1)!]
        const middle: V3 = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2]
        const reach = Math.max(...some.map((p) => Math.hypot(p[0] - middle[0], p[1] - middle[1], p[2] - middle[2])))
        f.set([...middle, reach], balls + ((count - each + i) / PER_BALL) * 4)
      }
    }
    o = balls + MAX_BALLS * 4
    if (count) put([(x0 + x1) / 2, (z0 + z1) / 2, (x1 - x0) / 2 + 1.5], (z1 - z0) / 2 + 1.5)
    else put([0, 0, 1], 1)
    const glows = o
    let glowing = 0
    for (const t of s.tiles) {
      if (!t.glow || glowing >= MAX_GLOWS) continue
      const wide = t.half?.[0] ?? 0.475
      f.set([...t.at, t.glow * wide * 2.1], glows + glowing++ * 4)
    }
    o = glows + MAX_GLOWS * 4
    const covers = o
    let covering = 0
    const cover = (p: V3, r: number) => {
      if (covering < MAX_OCCLUDERS) f.set([...p, r], covers + covering++ * 4)
    }
    for (const t of s.tiles) {
      const [w, h, d] = t.half ?? [0.475, TOP, 0.475]
      if (t.at[1] - h < TOP + 0.08) continue
      const parts = Math.max(1, Math.round(w / d))
      for (let i = 0; i < parts; i++) cover([t.at[0] + (((i + 0.5) / parts) * 2 - 1) * w, t.at[1], t.at[2]], (w / parts) * d * 1.2)
    }
    if (s.slab) {
      const { at: p, half } = s.slab
      for (let i = 0; i < 5; i++) cover([p[0] + (((i + 0.5) / 5) * 2 - 1) * half[0], Math.max(p[1] - half[1] * 0.55, 0.9), p[2]], half[0] * half[1] * 0.06)
    }
    f.set([count, glowing, covering, 1 / this.quality.shadow], counts)
    this.lines = count

    const { gl } = this
    gl.bindBufferBase(gl.UNIFORM_BUFFER, 0, this.frameBuffer)
    gl.bufferSubData(gl.UNIFORM_BUFFER, 0, f)
  }

  private drawShadow(s: WorldState): void {
    const { gl, programs } = this
    this.shadow.bind()
    gl.enable(gl.DEPTH_TEST)
    gl.depthMask(true)
    gl.clear(gl.DEPTH_BUFFER_BIT)
    gl.enable(gl.CULL_FACE)
    gl.enable(gl.POLYGON_OFFSET_FILL)
    gl.polygonOffset(1.5, 3)
    programs.fieldDepth!.use().matrix('uLight', this.sun)
    this.casting.draw(this.field.casting.count)
    programs.tileDepth!.use().matrix('uLight', this.sun)
    this.tileCasting.draw(this.tileCount)
    if (s.slab) this.slab.draw(1)
    programs.threadDepth!.use().matrix('uLight', this.sun)
    this.threads.draw(this.threadCount)
    gl.disable(gl.POLYGON_OFFSET_FILL)
  }

  /** The light of the threads, one layer after the other. */
  private light(): void {
    const { gl, volume } = this
    if (!volume || !this.volumeOld || !this.lines) return
    this.volumeOld = false
    gl.disable(gl.DEPTH_TEST)
    gl.disable(gl.CULL_FACE)
    gl.bindVertexArray(this.empty)
    const program = this.programs.volume!.use()
    for (let i = 0; i < LAYERS; i++) {
      volume.bind(i)
      program.set('uLayer', i)
      this.go()
    }
  }

  private drawScene(s: WorldState, to: Target): void {
    const { gl, programs } = this
    this.light()
    this.drawShadow(s)
    to.bind()
    gl.enable(gl.DEPTH_TEST)
    gl.depthMask(true)
    gl.depthFunc(gl.LEQUAL)
    gl.enable(gl.CULL_FACE)
    gl.clearBufferfi(gl.DEPTH_STENCIL, 0, 1, 0)
    texture(gl, 0, this.shadow.depth)
    texture(gl, 1, this.glyphs)
    programs.tile!.use()
    this.tiles.draw(this.tileCount)
    programs.thread!.use()
    this.threads.draw(this.threadCount)
    if (s.slab) {
      texture(gl, 2, this.pictures.get(s.slab.front) ?? this.paper)
      texture(gl, 3, this.pictures.get(s.slab.back) ?? this.paper)
      programs.screen!.use()
      this.slab.draw(1)
    }
    this.extra?.(s)
    if (this.volume) texture(gl, 1, this.volume.color, gl.TEXTURE_3D)
    programs.field!.use()
    this.near.draw(this.field.near.count)
    this.far.draw(this.field.far.count)
    gl.disable(gl.CULL_FACE)
    gl.bindVertexArray(this.empty)
    programs.floor!.use()
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
    programs.backdrop!.use()
    gl.drawArrays(gl.TRIANGLES, 0, 3)
    to.resolve()
  }

  /** `from`: what each of its samplers reads. */
  private pass(name: string, to: Target | null, from: Record<string, Target | null>): Program {
    const { gl } = this
    if (to) to.bind()
    else {
      gl.bindFramebuffer(gl.FRAMEBUFFER, null)
      gl.viewport(0, 0, this.width, this.height)
    }
    gl.disable(gl.DEPTH_TEST)
    gl.disable(gl.CULL_FACE)
    gl.bindVertexArray(this.empty)
    const program = this.programs[name]!.use()
    Object.entries(from).forEach(([sampler, t], i) => {
      texture(gl, i, t?.color ?? this.blank)
      program.set(`${sampler}Part`, ...(t?.part ?? [1, 1, 1, 1]))
    })
    return program
  }
  private go(): void {
    this.gl.drawArrays(this.gl.TRIANGLES, 0, 3)
  }

  private bloom(from: Target, [w, h]: readonly [number, number], gain: number): Target | null {
    const { gl, blooms } = this
    if (!blooms.length || gain <= 0) return null
    let source = from
    blooms.forEach((t, i) => {
      t.use(Math.ceil(w / (4 << i)), Math.ceil(h / (4 << i)))
      this.pass('down', t, { uFrom: source }).set('uFirst', i ? 0 : 1)
      this.go()
      source = t
    })
    gl.enable(gl.BLEND)
    gl.blendFunc(gl.ONE, gl.ONE)
    for (let i = blooms.length - 1; i > 0; i--) {
      this.pass('up', blooms[i - 1]!, { uFrom: blooms[i]! }).set('uGain', 0.9)
      this.go()
    }
    gl.disable(gl.BLEND)
    return blooms[0]!
  }

  /** Lens, bloom, tone and grain. `spread`: how much of the blur is still to be
   * done. `over`: how much of it covers what is there. */
  private finish(s: WorldState, from: Target, o: { spread?: number; over?: number; grain?: number; seed?: number } = {}): void {
    const { gl } = this
    const { mood } = s
    const [w, h] = from.size
    // The widest blur there is: the lens pass costs the same for any.
    const widest = h * 0.03 * (o.spread ?? 1)
    let soft: Target | null = null
    if (this.half && s.shot.lens > 0) {
      const [a, b] = this.half
      for (const t of this.half) t.use(Math.ceil(w / 2), Math.ceil(h / 2))
      this.pass('halve', a, { uFrom: from })
      this.go()
      this.pass('lens', b, { uFrom: a }).set('uMax', widest / 2)
      this.go()
      soft = b
    }
    const glow = this.bloom(soft ?? from, from.size, mood.bloom)
    this.pass('final', null, { uSharp: from, uSoft: soft, uBloom: glow })
      .set('uGrade', mood.exposure, mood.vignette, glow ? mood.bloom : 0, o.grain ?? 0.012)
      .set('uMixes', soft ? widest : 0, o.seed ?? 0, 0, 0)
    const over = o.over ?? 1
    if (over < 1) {
      gl.enable(gl.BLEND)
      gl.blendColor(0, 0, 0, over)
      gl.blendFunc(gl.CONSTANT_ALPHA, gl.ONE_MINUS_CONSTANT_ALPHA)
    }
    this.go()
    gl.disable(gl.BLEND)
  }
  /** One picture, now, drawn with this share of the pixels each way. */
  live(s: WorldState, part = 1): void {
    if (this.lost || !this.live_) return
    this.live_.use(Math.ceil(this.width * part), Math.ceil(this.height * part))
    this.place(s)
    this.setFrame(s, STILL, 1, this.live_)
    this.drawScene(s, this.live_)
    if (this.still_) this.still_.done = 0
    this.finish(s, this.live_)
  }

  /** Adds `more` samples to a better picture of something that stands still.
   * True when it has them all. Call `live` once before. */
  refine(s: WorldState, more: number): boolean {
    const total = this.quality.still
    if (this.lost || !this.live_ || !total) return true
    if (!this.still_) {
      const [w, h] = [this.width, this.height]
      this.still_ = { sum: new Target(this.gl, w, h, { format: this.hdr }), one: new Target(this.gl, w, h, { format: this.hdr, depth: true }), done: 0 }
    }
    const still = this.still_
    const end = Math.min(total, still.done + more)
    for (; still.done < end; still.done++) this.sample(s, still.one, still.sum, still.done, 1 / total)
    return still.done >= total
  }

  /** Shows `share` of the better picture over the live one. */
  develop(s: WorldState, share: number): void {
    if (this.lost || !this.live_ || !this.still_) return
    if (share < 1) this.finish(s, this.live_)
    this.finish(s, this.still_.sum, { spread: gap(this.quality.still), over: share })
  }

  private sample(s: WorldState, one: Target, sum: Target, n: number, weight: number): void {
    const { gl } = this
    this.setFrame(s, nudge(n), 0.35, one)
    this.drawScene(s, one)
    const copy = this.pass('copy', sum, { uFrom: one })
    if (n === 0) {
      gl.clearColor(0, 0, 0, 0)
      gl.clear(gl.COLOR_BUFFER_BIT)
    }
    copy.set('uGain', weight)
    gl.enable(gl.BLEND)
    gl.blendFunc(gl.ONE, gl.ONE)
    this.go()
    gl.disable(gl.BLEND)
  }

  /** A frame of film: `samples` moments while the shutter is open. */
  film(at: (t: number) => WorldState, t: number, shutter: number, samples: number, target: { sum: Target; one: Target }, grain = 0): void {
    let s = at(t)
    for (let n = 0; n < samples; n++) {
      if (shutter > 0 || n === 0) {
        s = at(t + (spread(n, 6) - 0.5) * shutter)
        this.place(s)
      }
      this.sample(s, target.one, target.sum, n, 1 / samples)
    }
    this.finish(at(t), target.sum, { spread: gap(samples), grain, seed: Math.round(t * 1000) })
  }

  filmTarget(): { sum: Target; one: Target } {
    const { gl, width: w, height: h } = this
    return { sum: new Target(gl, w, h, { format: gl.RGBA32F, linear: false }), one: new Target(gl, w, h, { format: gl.RGBA16F, samples: 4, depth: true }) }
  }

  /** Another one draws on the canvas from here on. */
  retire(): void {
    this.canvas.removeEventListener('webglcontextlost', this.drop)
    if (!this.lost) this.release()
  }

  destroy(): void {
    this.retire()
    this.gl.getExtension('WEBGL_lose_context')?.loseContext()
  }
}

/** Sharp pictures added up leave gaps between them where the lens blurs a
 * lot. This share of the blur, once more, closes the gaps. */
const gap = (samples: number): number => 2.2 / Math.sqrt(samples)

/** Where the mist begins and is complete. It keeps its distance from what the
 * camera looks at. */
const mist = (s: WorldState): [number, number] => {
  const far = Math.max(1, s.shot.dist / 17)
  const [a, b] = s.air ?? [1, 1]
  return [s.mood.fogNear * far * a, s.mood.fogFar * far * b]
}

const slabTile = (s: SlabSpec): TileSpec => ({
  at: s.at,
  turn: s.turn,
  half: s.half,
  round: 0.08,
  up: hex('#1c1418'),
  coat: 0.6,
})
