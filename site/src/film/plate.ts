/** The white plate the film opens on, with a line of code cut through it. */

import { Program, texture } from '../gl/gl'
import { FRAME, GLYPHS } from '../gl/shaders'
import type { Renderer } from '../render/renderer'

export interface Plate {
  /** Height of its upper side, and how thick it is. */
  y: number
  deep: number
  /** Middle of the semicolon's dot, and the way the line runs. */
  dot: [number, number]
  yaw: number
  /** Size of the type. */
  em: number
  lines: string[]
  /** How many characters of the last line are typed, and the caret after them. */
  typed: number
  caret: number
}

/** The dot of `;` in JetBrains Mono Bold, in ems from the middle of its
 * character: as high as this, as wide as this. */
export const DOT = { up: 0.111, radius: 0.094 }
export const ADVANCE = 0.6
export const LEADING = 1.5

const VERTEX = /* glsl */ `
${FRAME}
uniform vec4 uPlate;  // height, depth, em, yaw
uniform vec4 uAt;     // the dot: x, z
out vec3 vWorld;
void main() {
  vec2 q = vec2(gl_VertexID & 1, gl_VertexID >> 1) * 2. - 1.;
  vWorld = vec3(uAt.x + q.x * 300., uPlate.x, uAt.y + q.y * 300.);
  gl_Position = uViewProj * vec4(vWorld, 1.);
}
`

const FRAGMENT = /* glsl */ `
${FRAME}
${GLYPHS}
uniform vec4 uPlate;
uniform vec4 uAt;     // the dot: x, z; characters shown of the last line; caret
uniform vec4 uRows;   // characters: first line, last line; lines
uniform uvec4 uText[4];
in vec3 vWorld;
out vec4 outColor;

float dash(vec2 p, vec2 half_) { p = abs(p) - half_; return -(length(max(p, 0.)) + min(max(p.x, p.y), 0.)); }

/** Distance to what is cut out, in ems, from the middle of the dot. */
float cut(vec2 p, float px) {
  p.y += ${DOT.up};
  float n = uRows.y;
  // From the middle of the last character to the start of its line.
  float x = p.x / ADVANCE + n - .5;
  float d = -1.;
  int row = 0;
  float count = uRows.x, line = p.y;
  if (uRows.z < 1.5 || p.y < ${LEADING / 2}) { row = 2; count = uAt.z; }
  else line = p.y - ${LEADING.toFixed(2)};
  vec2 q = vec2((x - count * .5) * ADVANCE, line);
  if (x >= 0. && x < count) {
    int i = int(x);
    uvec4 part = uText[row + (i >> 4)];
    d = inkOf(fract(x), line, (part[(i >> 2) & 3] >> uint(8 * (i & 3))) & 255u, px);
  }
  if (uAt.z > n - .5) d = max(d, ${DOT.radius} - length(p - vec2(0., ${DOT.up})));
  if (uAt.w > 0.) d = max(d, dash(vec2((x - uAt.z - .12) * ADVANCE, p.y + .02), vec2(.030, .50)));
  return d;
}

void main() {
  float c = cos(uPlate.w), s = sin(uPlate.w), em = uPlate.z;
  vec3 v = vWorld - uEye.xyz;
  float far = length(v);
  v /= far;
  vec2 w = (vWorld.xz - uAt.xy) / em;
  vec2 p = vec2(c * w.x - s * w.y, -(s * w.x + c * w.y));
  float px = max(length(dFdx(p)), length(dFdy(p)));
  // Down through the cut, as far as the plate is thick.
  vec2 slide = vec2(c * v.x - s * v.z, -(s * v.x + c * v.z)) / max(-v.y, .02);
  float deep = uPlate.y / em;
  float top = cut(p, px);
  vec3 white = vec3(.905, .885, .862);
  float edge = clamp(top / px + .5, 0., 1.);
  // A round edge that turns away from the light.
  vec3 color = white * mix(.80, 1., smoothstep(0., .035, -top));
  if (edge > 0.) {
    float hit = -1.;
    const int N = 36;
    float last = 0.;
    for (int i = 1; i <= N; i++) {
      float t = deep * float(i) / float(N);
      if (cut(p + slide * t, px) < 0.) {
        float a = last, b = t;
        for (int j = 0; j < 5; j++) { float m = (a + b) * .5; if (cut(p + slide * m, px) < 0.) b = m; else a = m; }
        hit = b;
        break;
      }
      last = t;
    }
    if (hit < 0.) {
      if (edge > .5) discard;
      outColor = vec4(color, .5);
      return;
    }
    float t = hit / deep;
    vec3 wall = white * mix(.62, .035, pow(t, .55));
    color = mix(color, wall, edge);
  }
  outColor = vec4(color, .5);
}
`

const pack = (line: string): Uint32Array => {
  const out = new Uint32Array(8)
  for (let i = 0; i < line.length; i++) out[i >> 2]! |= line.charCodeAt(i) << (8 * (i & 3))
  return out
}

/** Draws the plate as part of the renderer's scene. */
export function plateDrawer(renderer: Renderer): (p: Plate) => void {
  const { gl } = renderer
  const program = new Program(gl, 'plate', VERTEX, FRAGMENT, ['uUnused', 'uGlyphs'])
  const empty = gl.createVertexArray()
  return (p) => {
    const [first, last] = p.lines.length > 1 ? [p.lines[0]!, p.lines[1]!] : ['', p.lines[0]!]
    program.use()
    program.set('uPlate', p.y, p.deep, p.em, p.yaw)
    program.set('uAt', p.dot[0], p.dot[1], p.typed, p.caret)
    program.set('uRows', first.length, last.length, p.lines.length, 0)
    const text = new Uint32Array(16)
    text.set(pack(first), 0)
    text.set(pack(last), 8)
    gl.uniform4uiv(gl.getUniformLocation(program.handle, 'uText'), text)
    texture(gl, 1, renderer.glyphs)
    gl.disable(gl.CULL_FACE)
    gl.bindVertexArray(empty)
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
    gl.enable(gl.CULL_FACE)
  }
}
