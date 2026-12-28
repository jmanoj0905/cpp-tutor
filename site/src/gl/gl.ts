/** A thin layer over WebGL2: programs, buffers and render targets. */

export type GL = WebGL2RenderingContext

export class Program {
  readonly handle: WebGLProgram
  private uniforms: Map<string, { at: WebGLUniformLocation; type: number }> | null = null
  private readonly shaders: WebGLShader[]

  constructor(
    private readonly gl: GL,
    private readonly name: string,
    vertex: string,
    fragment: string,
    private readonly samplers: string[] = [],
  ) {
    const compile = (type: number, source: string) => {
      const s = gl.createShader(type)!
      gl.shaderSource(s, `#version 300 es\nprecision highp float;\nprecision highp int;\nprecision highp sampler2DShadow;\n${source}`)
      gl.compileShader(s)
      return s
    }
    this.shaders = [compile(gl.VERTEX_SHADER, vertex), compile(gl.FRAGMENT_SHADER, fragment)]
    this.handle = gl.createProgram()!
    for (const s of this.shaders) gl.attachShader(this.handle, s)
    gl.linkProgram(this.handle)
  }

  /** Asks without waiting for the driver. */
  ready(parallel: KHR_parallel_shader_compile | null): boolean {
    return !parallel || this.gl.isContextLost() || !!this.gl.getProgramParameter(this.handle, parallel.COMPLETION_STATUS_KHR)
  }

  /** Reads the uniforms; the first call waits for the compiler. */
  private link() {
    const { gl, handle } = this
    if (!gl.getProgramParameter(handle, gl.LINK_STATUS) && !gl.isContextLost()) {
      const log = this.shaders.map((s) => gl.getShaderInfoLog(s)).join('\n') + gl.getProgramInfoLog(handle)
      throw new Error(`${this.name}: ${log}`)
    }
    for (const s of this.shaders) gl.deleteShader(s)
    const map = new Map<string, { at: WebGLUniformLocation; type: number }>()
    const n = (gl.getProgramParameter(handle, gl.ACTIVE_UNIFORMS) as number) || 0
    for (let i = 0; i < n; i++) {
      const u = gl.getActiveUniform(handle, i)!
      const at = gl.getUniformLocation(handle, u.name)
      if (at) map.set(u.name.replace('[0]', ''), { at, type: u.type })
    }
    const block = gl.getUniformBlockIndex(handle, 'Frame')
    if (block !== gl.INVALID_INDEX) gl.uniformBlockBinding(handle, block, 0)
    gl.useProgram(handle)
    this.samplers.forEach((s, unit) => {
      const u = map.get(s)
      if (u) gl.uniform1i(u.at, unit)
    })
    this.uniforms = map
    return map
  }

  use(): this {
    if (!this.uniforms) this.link()
    this.gl.useProgram(this.handle)
    return this
  }

  set(name: string, ...v: number[]): this {
    const u = this.uniforms!.get(name)
    if (!u) return this
    const { gl } = this
    if (u.type === gl.FLOAT) gl.uniform1f(u.at, v[0]!)
    else if (u.type === gl.FLOAT_VEC2) gl.uniform2f(u.at, v[0]!, v[1]!)
    else if (u.type === gl.FLOAT_VEC3) gl.uniform3f(u.at, v[0]!, v[1]!, v[2]!)
    else if (u.type === gl.FLOAT_VEC4) gl.uniform4f(u.at, v[0]!, v[1]!, v[2]!, v[3]!)
    else gl.uniform1i(u.at, v[0]!)
    return this
  }

  matrix(name: string, m: Float32Array): this {
    const u = this.uniforms!.get(name)
    if (u) this.gl.uniformMatrix4fv(u.at, false, m)
    return this
  }
}

export function texture(gl: GL, unit: number, t: WebGLTexture | null, kind: number = gl.TEXTURE_2D): void {
  gl.activeTexture(gl.TEXTURE0 + unit)
  gl.bindTexture(kind, t)
}

/** A stack of small pictures that reads as one volume, smooth in all directions. */
export class Layers {
  readonly color: WebGLTexture
  private readonly fbos: WebGLFramebuffer[]

  constructor(
    private readonly gl: GL,
    private readonly width: number,
    private readonly height: number,
    count: number,
  ) {
    this.color = gl.createTexture()!
    gl.bindTexture(gl.TEXTURE_3D, this.color)
    gl.texStorage3D(gl.TEXTURE_3D, 1, gl.RGBA16F, width, height, count)
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MIN_FILTER, gl.LINEAR)
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MAG_FILTER, gl.LINEAR)
    for (const side of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T, gl.TEXTURE_WRAP_R]) gl.texParameteri(gl.TEXTURE_3D, side, gl.CLAMP_TO_EDGE)
    this.fbos = Array.from({ length: count }, (_, layer) => {
      const fbo = gl.createFramebuffer()!
      gl.bindFramebuffer(gl.FRAMEBUFFER, fbo)
      gl.framebufferTextureLayer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, this.color, 0, layer)
      return fbo
    })
  }

  bind(layer: number): void {
    const { gl } = this
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.fbos[layer]!)
    gl.viewport(0, 0, this.width, this.height)
  }
}

/** Somewhere to draw. With `samples` it is drawn multisampled and `resolve`
 * copies it into `color`. */
export class Target {
  /** What is drawn into and read, from the lower left corner. A new size of
   * this costs nothing, one of the target itself stops everything. */
  private used: [number, number]
  readonly fbo: WebGLFramebuffer
  readonly color: WebGLTexture | null = null
  readonly depth: WebGLTexture | null = null
  private readonly multi: { fbo: WebGLFramebuffer; buffers: WebGLRenderbuffer[] } | null = null
  private readonly buffers: WebGLRenderbuffer[] = []

  constructor(
    private readonly gl: GL,
    readonly width: number,
    readonly height: number,
    o: { format?: number; samples?: number; depth?: boolean; linear?: boolean; shadow?: boolean },
  ) {
    this.used = [width, height]
    const bind = (fbo: WebGLFramebuffer) => gl.bindFramebuffer(gl.FRAMEBUFFER, fbo)
    this.fbo = gl.createFramebuffer()!
    bind(this.fbo)
    if (o.shadow) {
      this.depth = gl.createTexture()!
      gl.bindTexture(gl.TEXTURE_2D, this.depth)
      gl.texStorage2D(gl.TEXTURE_2D, 1, gl.DEPTH_COMPONENT24, width, height)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_COMPARE_MODE, gl.COMPARE_REF_TO_TEXTURE)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_COMPARE_FUNC, gl.LEQUAL)
      this.filter(gl.LINEAR)
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.TEXTURE_2D, this.depth, 0)
      gl.drawBuffers([gl.NONE])
      gl.readBuffer(gl.NONE)
      return
    }
    const format = o.format ?? gl.RGBA8
    this.color = gl.createTexture()!
    gl.bindTexture(gl.TEXTURE_2D, this.color)
    gl.texStorage2D(gl.TEXTURE_2D, 1, format, width, height)
    this.filter(o.linear === false ? gl.NEAREST : gl.LINEAR)
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, this.color, 0)
    const renderbuffer = (kind: number, at: number) => {
      const b = gl.createRenderbuffer()!
      gl.bindRenderbuffer(gl.RENDERBUFFER, b)
      gl.renderbufferStorageMultisample(gl.RENDERBUFFER, o.samples ?? 0, kind, width, height)
      gl.framebufferRenderbuffer(gl.FRAMEBUFFER, at, gl.RENDERBUFFER, b)
      return b
    }
    if (o.samples) {
      const fbo = gl.createFramebuffer()!
      bind(fbo)
      this.multi = { fbo, buffers: [renderbuffer(format, gl.COLOR_ATTACHMENT0)] }
      if (o.depth) this.multi.buffers.push(renderbuffer(gl.DEPTH_COMPONENT24, gl.DEPTH_ATTACHMENT))
    } else if (o.depth) {
      this.buffers.push(renderbuffer(gl.DEPTH_COMPONENT24, gl.DEPTH_ATTACHMENT))
    }
  }

  private filter(f: number) {
    const { gl } = this
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, f)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, f)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
  }

  complete(): boolean {
    const { gl } = this
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.multi?.fbo ?? this.fbo)
    return gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE
  }

  use(width: number, height: number): void {
    this.used = [Math.min(this.width, width), Math.min(this.height, height)]
  }
  get size(): readonly [number, number] {
    return this.used
  }
  /** The used part of the whole, and the middle of its last pixel. */
  get part(): [number, number, number, number] {
    const [[w, h], { width, height }] = [this.used, this]
    return [w / width, h / height, (w - 0.5) / width, (h - 0.5) / height]
  }

  bind(): void {
    const { gl } = this
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.multi?.fbo ?? this.fbo)
    gl.viewport(0, 0, ...this.used)
  }

  resolve(): void {
    const { gl } = this
    const [w, h] = this.used
    if (!this.multi) return
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, this.multi.fbo)
    gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, this.fbo)
    gl.blitFramebuffer(0, 0, w, h, 0, 0, w, h, gl.COLOR_BUFFER_BIT, gl.NEAREST)
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, this.multi.fbo)
    gl.invalidateFramebuffer(gl.READ_FRAMEBUFFER, [gl.COLOR_ATTACHMENT0, gl.DEPTH_ATTACHMENT])
  }

  destroy(): void {
    const { gl } = this
    gl.deleteFramebuffer(this.fbo)
    gl.deleteTexture(this.color)
    gl.deleteTexture(this.depth)
    if (this.multi) gl.deleteFramebuffer(this.multi.fbo)
    for (const b of [...this.buffers, ...(this.multi?.buffers ?? [])]) gl.deleteRenderbuffer(b)
  }
}

export interface Mesh {
  /** Interleaved floats: `stride` of them a vertex. */
  data: Float32Array
  stride: number
  index: Uint16Array
}

type Slot = { size: number; integer?: boolean }

/** Copies of a mesh, each with its own row of numbers. */
export class Instances {
  private readonly vao: WebGLVertexArrayObject
  private readonly buffer: WebGLBuffer
  private room = 0
  private readonly count: number

  /** The mesh fills the first attributes, `slots` the ones after. */
  constructor(
    private readonly gl: GL,
    mesh: Mesh,
    meshSlots: number[],
    readonly slots: Slot[],
  ) {
    this.count = mesh.index.length
    this.vao = gl.createVertexArray()!
    gl.bindVertexArray(this.vao)
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer())
    gl.bufferData(gl.ARRAY_BUFFER, mesh.data, gl.STATIC_DRAW)
    let at = 0
    let offset = 0
    for (const size of meshSlots) {
      gl.enableVertexAttribArray(at)
      gl.vertexAttribPointer(at++, size, gl.FLOAT, false, mesh.stride * 4, offset * 4)
      offset += size
    }
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer())
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, mesh.index, gl.STATIC_DRAW)
    this.buffer = gl.createBuffer()!
    gl.bindBuffer(gl.ARRAY_BUFFER, this.buffer)
    const stride = slots.reduce((n, s) => n + s.size, 0) * 4
    offset = 0
    for (const s of slots) {
      gl.enableVertexAttribArray(at)
      if (s.integer) gl.vertexAttribIPointer(at, s.size, gl.UNSIGNED_INT, stride, offset * 4)
      else gl.vertexAttribPointer(at, s.size, gl.FLOAT, false, stride, offset * 4)
      gl.vertexAttribDivisor(at++, 1)
      offset += s.size
    }
    gl.bindVertexArray(null)
  }

  upload(data: Float32Array, floats: number): void {
    const { gl } = this
    gl.bindBuffer(gl.ARRAY_BUFFER, this.buffer)
    if (floats > this.room) {
      this.room = Math.max(floats, data.length)
      gl.bufferData(gl.ARRAY_BUFFER, this.room * 4, gl.DYNAMIC_DRAW)
    }
    if (floats) gl.bufferSubData(gl.ARRAY_BUFFER, 0, data, 0, floats)
  }

  draw(n: number): void {
    if (!n) return
    this.gl.bindVertexArray(this.vao)
    this.gl.drawElementsInstanced(this.gl.TRIANGLES, this.count, this.gl.UNSIGNED_SHORT, 0, n)
  }
}
