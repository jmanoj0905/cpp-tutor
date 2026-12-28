/** Every shader. All of them share the `Frame` block, filled by the renderer. */

export const MAX_LINES = 32
/** So many pieces of a thread share a ball around them. */
export const PER_BALL = 4
export const MAX_BALLS = MAX_LINES / PER_BALL
export const MAX_GLOWS = 12
export const MAX_OCCLUDERS = 16

export const FRAME = /* glsl */ `
layout(std140) uniform Frame {
  mat4 uViewProj;
  mat4 uShadowMatrix;
  vec4 uEye;         // where the camera is
  vec4 uRayX;        // the view ray of a pixel is Z + x X + y Y; the three
  vec4 uRayY;        // last numbers are the way the camera looks
  vec4 uRayZ;
  vec4 uSkyLow;      // rgb, exposure
  vec4 uSkyHigh;     // rgb, vignette
  vec4 uFog;         // starts, ends, strength of the light overhead
  vec4 uVeil;        // the words' right and lower edge, thicker air there, aspect
  vec4 uDomeLow;     // rgb
  vec4 uDomeHigh;    // rgb
  vec4 uKeyDir;      // towards the light, width of its shadow's edge
  vec4 uKeyColor;    // rgb, half size of the light
  vec4 uSurface;     // rough, coat, coat rough, coat on live cells
  vec4 uGround;      // light the field throws back: rgb
  vec4 uLens;        // radius, distance in focus, half height, pixels high
  vec4 uGlowColor;   // rgb of live cells
  vec4 uThreadColor; // rgb of threads, how bright the brightest is
  vec4 uCounts;      // lines, glows, occluders, texel of the shadow map
  vec4 uFace[8];     // rgb of a tile's side
  vec4 uLine[${MAX_LINES}];   // points along the threads, light of the piece after each
  vec4 uBall[${MAX_BALLS}];    // around every ${PER_BALL} pieces, and its radius
  vec4 uSpread;      // middle and size of the threads over the field, x and z
  vec4 uGlow[${MAX_GLOWS}];   // live cells, light
  vec4 uOcc[${MAX_OCCLUDERS}];    // things above the field, radius squared
};
`

/** The volume of light over the field: how many layers, the height of the
 * lowest, and from one to the next. */
export const LAYERS = 6
const HEIGHTS = /* glsl */ `
const float LAYERS = ${LAYERS}., LOWEST = -.36, BETWEEN = .4;
`

const LIGHT = /* glsl */ `
${HEIGHTS}
uniform sampler2DShadow uShadowMap;

vec3 sky(float y) {
  return mix(uSkyLow.rgb, uSkyHigh.rgb, smoothstep(0., .42, y));
}
float sq(float x) { return x * x; }

/** The light as a soft box: how much of it a reflection sees. */
float softbox(vec3 d, float blur) {
  vec3 z = uKeyDir.xyz;
  vec3 x = normalize(cross(vec3(0., 1., 0.), z));
  vec3 y = cross(z, x);
  float f = dot(d, z);
  if (f <= 0.) return 0.;
  vec2 p = vec2(dot(d, x), dot(d, y)) / f;
  vec2 h = vec2(uKeyColor.w * 1.7, uKeyColor.w);
  vec2 b = vec2(blur + .02);
  vec2 m = smoothstep(h + b, h - b, abs(p));
  return m.x * m.y * (h.x * h.y) / ((h.x + blur) * (h.y + blur));
}
vec3 dome(vec3 d, float blur) {
  return mix(uDomeLow.rgb, uDomeHigh.rgb, smoothstep(-.15 - blur, 1. + blur * .4, d.y));
}
/** A wide light overhead, for round edges and turning tiles: what lies flat
 * would only go grey under it. */
float overhead(vec3 d, float blur) {
  return smoothstep(.66 - blur, .72 + blur, d.y) * smoothstep(1. + blur, .94 - blur, d.y) * uFog.z;
}

float shadow(vec3 p, vec3 n) {
  if (uCounts.w == 0.) return 1.;
  vec4 q = uShadowMatrix * vec4(p + n * .03, 1.);
  vec3 s = q.xyz * .5 + .5;
  if (any(lessThan(s, vec3(0.))) || any(greaterThan(s, vec3(1.)))) return 1.;
  float r = uKeyDir.w;
  float sum = 0.;
  #define TAP(X, Y) sum += texture(uShadowMap, vec3(s.xy + vec2(X, Y) * r, s.z));
  TAP(-.33, -.93) TAP(.52, -.76) TAP(-.86, -.34) TAP(.05, -.42) TAP(.89, -.21)
  TAP(-.45, .08) TAP(.42, .12) TAP(-.90, .42) TAP(-.12, .55) TAP(.80, .50)
  TAP(.33, .88) TAP(-.47, .85)
  #undef TAP
  float edge = smoothstep(1., .85, max(abs(q.x), abs(q.y)));
  return mix(1., sum / 12., edge);
}

/** What floats above the field keeps some of the sky from it. */
float covered(vec3 p, vec3 n) {
  float k = 1.;
  for (int i = 0; i < int(uCounts.z); i++) {
    vec3 d = uOcc[i].xyz - p;
    float l = dot(d, d);
    float f = max(dot(n, d) * inversesqrt(l), 0.);
    k *= 1. - f * uOcc[i].w / (l + uOcc[i].w);
  }
  return k;
}

#ifdef VOLUME
/** Light of the threads near the ground: where it comes from, and how much. */
uniform highp sampler3D uVolume;
vec3 threadlight(vec3 p, vec3 n) {
  vec2 q = (p.xz - uSpread.xy) / uSpread.zw;
  vec4 v = texture(uVolume, vec3(q / (1. + abs(q)) * .5 + .5, ((p.y - LOWEST) / BETWEEN + .5) / LAYERS));
  return max(dot(n, v.xyz) + .1 * v.w, 0.) * uThreadColor.rgb;
}
#else
vec3 threadlight(vec3 p, vec3 n) {
  float sum = 0.;
  for (int i = 0; i + 1 < int(uCounts.x); i++) {
    vec3 m = (uLine[i].xyz + uLine[i + 1].xyz) * .5 - p;
    float l = dot(m, m);
    sum += uLine[i].w * max(dot(n, m) * inversesqrt(l) + .1, 0.) / (l + .12);
  }
  return sum * uThreadColor.rgb;
}
#endif
/** The threads as the coat mirrors them. */
vec3 threadshine(vec3 p, vec3 r, float blur) {
  float best = 1e6, wide = 1.;
  for (int g = 0; g * ${PER_BALL} + 1 < int(uCounts.x); g++) {
    // Most rays pass far from most pieces.
    vec3 c = uBall[g].xyz - p;
    float far = max(dot(c, r), 0.), reach = uBall[g].w;
    if (dot(c, c) - far * far > sq(reach + 2.4 * (.035 + (far + reach) * blur))) continue;
    for (int i = g * ${PER_BALL}; i < (g + 1) * ${PER_BALL}; i++) {
      if (uLine[i].w <= 0.) continue;
      // Where the ray and this piece come closest.
      vec3 a = uLine[i].xyz - p;
      vec3 u = uLine[i + 1].xyz - uLine[i].xyz;
      float b = dot(r, u), c = dot(u, u), d = dot(r, a);
      float k = clamp((b * d - dot(u, a)) / max(c - b * b, 1e-4), 0., 1.);
      vec3 q = a + u * k;
      float t = max(dot(q, r), 0.);
      float w = .035 + t * blur;
      float near = (dot(q, q) - t * t) / (w * w);
      if (near < best) { best = near; wide = w; }
    }
  }
  return exp(-best) * .1 / wide * uThreadColor.w * uThreadColor.rgb;
}

/** Light of the threads and live cells, and the two mirrored in the coat: what
 * falls on the surface, and what it shows. */
void glowing(vec3 p, vec3 n, vec3 r, float blur, out vec3 falls, out vec3 shows) {
  falls = shows = vec3(0.);
  int cells = int(uCounts.y);
  if (uCounts.x > 0.) {
    falls += threadlight(p, n);
    shows += threadshine(p, r, blur);
  }
  if (cells > 0) {
    float sum = 0., best = 1e6, share = 0.;
    for (int i = 0; i < cells; i++) {
      vec3 c = uGlow[i].xyz - p;
      float l = dot(c, c);
      sum += uGlow[i].w * max(dot(n, c) * inversesqrt(l) + .12, 0.) / (l + .3);
      float t = max(dot(c, r), 0.);
      vec3 q = max(abs(r * t - c) - vec3(.40, .26, .40), 0.);
      float w = .05 + t * blur;
      float near = dot(q, q) / (w * w);
      if (near < best) { best = near; share = uGlow[i].w * .35 / (.35 + t * blur * 2.); }
    }
    falls += sum * uGlowColor.rgb;
    shows += exp(-best) * share * uGlowColor.rgb;
  }
}

struct Surface {
  vec3 p, n, albedo, emit;
  float open;    // sky seen, 0 to 1, for the way the surface faces
  float bounce;  // field seen
  float key;     // key light let through by the neighbours
  float rough, coat;
};

vec3 shade(Surface s) {
  vec3 v = normalize(uEye.xyz - s.p);
  float nv = max(dot(s.n, v), .02);
  vec3 r = reflect(-v, s.n);
  float cover = covered(s.p, s.n);
  float open = s.open * cover;

  float nl = dot(s.n, uKeyDir.xyz);
  float key = nl > 0. ? s.key * shadow(s.p, s.n) : 0.;
  // Light goes a little way into the material before it comes back out.
  float lit = max((nl + .12) / 1.12, 0.) * mix(.0, 1., key);
  // Light that bounced between tiles takes their colour with it.
  vec3 a = s.albedo;
  vec3 deep = max(vec3(open), ((open * (2.0404 * a - .3324) + (-4.7951 * a + .6417)) * open + (2.7552 * a + .6903)) * open);
  float cr = uSurface.z;
  vec3 falls, shows;
  glowing(s.p, s.n, r, cr * .55, falls, shows);
  vec3 e = uKeyColor.rgb * lit
    + mix(uDomeLow.rgb, uDomeHigh.rgb, s.n.y * .5 + .5) * deep
    + uGround.rgb * s.bounce * cover
    + falls * mix(.25, 1., s.open);
  vec3 color = a * e + s.emit;

  // A mirror sees less between tiles than a matt surface does.
  float seen = clamp(pow(nv + open, exp2(-7. * s.rough - 1.)) - 1. + open, 0., 1.);
  float f = pow(1. - nv, 5.);
  vec3 base = dome(r, s.rough) + uKeyColor.rgb * softbox(r, s.rough * .9) * key * 2.;
  color += base * seen * (.04 + (.75 - s.rough * .6) * f);
  float fc = (.04 + .96 * f) * s.coat;
  vec3 coat = dome(r, cr) + uKeyColor.rgb * (softbox(r, cr * .8) * key * 5. + overhead(r, cr) * smoothstep(.998, .97, s.n.y)) + shows * mix(.4, 1., seen);
  return color * (1. - fc) + coat * seen * fc;
}

/** Colour, and how far out of focus it is. */
vec4 finish(vec3 color, vec3 p) {
  vec3 d = p - uEye.xyz;
  float dist = length(d);
  float f = smoothstep(uFog.x, uFog.y, dist);
  // Behind the words, close to the ground: what stands out of it stays clear.
  vec2 at = vec2(gl_FragCoord.x / uVeil.w, uLens.w - gl_FragCoord.y) / uLens.w;
  vec2 under = 1. - smoothstep(uVeil.xy - vec2(.08, .05), uVeil.xy + vec2(.15, .08), at);
  f = 1. - (1. - f) * (1. - uVeil.z * under.x * under.y * (1. - smoothstep(.45, .7, p.y)));
  color = mix(color, sky(d.y / dist), f);
  float z = max(dot(d, vec3(uRayX.w, uRayY.w, uRayZ.w)), .05);
  float blur = uLens.x * (1. / z - 1. / uLens.y) / uLens.z * uLens.w * .5;
  return vec4(min(color, vec3(60.)), clamp(blur / (uLens.w * .03), -1., 1.) * .5 + .5);
}
`

const TILES = /* glsl */ `
const float GAP = .05;

/** Sky and field seen by a point on a tile among its neighbours, and what the
 * neighbours let through of the key light. near: tops of the tiles to the
 * west, east, north and south. */
void among(vec3 p, vec3 n, vec3 centre, vec2 half_, float own, vec4 near, inout Surface s) {
  vec4 d = max(vec4(p.x - centre.x + half_.x, centre.x + half_.x - p.x, p.z - centre.z + half_.y, centre.z + half_.y - p.z) + GAP, vec4(GAP * .6));
  vec4 h = near - p.y;
  vec4 up = .5 + .5 * d / sqrt(d * d + max(h, 0.) * max(h, 0.));
  float top = up.x * up.y * up.z * up.w;
  vec4 face = max(vec4(-n.x, n.x, -n.z, n.z), 0.);
  face *= face;
  vec4 wall = max(h, 0.) / sqrt(d * d + max(h, 0.) * max(h, 0.));
  vec4 side = .5 * (1. - wall);
  float y = max(n.y, 0.);
  s.open = y * y * top + dot(face, side);
  float below = smoothstep(.0, -.35, max(max(h.x, h.y), max(h.z, h.w)));
  s.bounce = dot(face, .5 * (1. - wall)) * mix(.6, 1., below) + max(-n.y, 0.) * .8;

  vec3 l = uKeyDir.xyz;
  vec2 to = vec2(l.x > 0. ? d.y : d.x, l.z > 0. ? d.w : d.z) / max(abs(l.xz), vec2(.02));
  vec2 tops = min(vec2(l.x > 0. ? near.y : near.x, l.z > 0. ? near.w : near.z), own + .01);
  vec2 clear = smoothstep(-.035, .035, p.y + l.y * to - tops);
  s.key = clear.x * clear.y;
}
`

/** The field: thousands of the same tile. */
export const FIELD_VERTEX = /* glsl */ `
${FRAME}
layout(location = 0) in vec3 aCorner;
layout(location = 1) in vec3 aNormal;
layout(location = 2) in vec4 iPlace;  // centre, turn
layout(location = 3) in vec4 iTile;   // half width, side up, side down, shade
layout(location = 4) in vec4 iNear;   // tops of the neighbours
#ifdef DEPTH
uniform mat4 uLight;
#else
out vec3 vWorld;
out vec3 vNormal;
out float vY;
flat out vec4 vPlace;
flat out vec4 vTile;
flat out vec4 vNear;
#endif
const vec3 HALF = vec3(.475, .33, .475);
const float R = .075;
void main() {
  vec3 half_ = vec3(iTile.x, HALF.yz);
  vec3 q = aCorner * (half_ - R) + aNormal * R;
  float c = cos(iPlace.w), s = sin(iPlace.w);
  vec3 p = vec3(q.x, c * q.y - s * q.z, s * q.y + c * q.z) + iPlace.xyz;
#ifdef DEPTH
  gl_Position = uLight * vec4(p, 1.);
#else
  vNormal = vec3(aNormal.x, c * aNormal.y - s * aNormal.z, s * aNormal.y + c * aNormal.z);
  vWorld = p;
  vY = q.y;
  vPlace = iPlace;
  vTile = iTile;
  vNear = iNear;
  gl_Position = uViewProj * vec4(p, 1.);
#endif
}
`

export const FIELD_FRAGMENT = /* glsl */ `
${FRAME}
${LIGHT}
${TILES}
in vec3 vWorld;
in vec3 vNormal;
in float vY;
flat in vec4 vPlace;
flat in vec4 vTile;
flat in vec4 vNear;
out vec4 outColor;
void main() {
  Surface s;
  s.p = vWorld;
  s.n = normalize(vNormal);
  vec3 up = uFace[int(vTile.y)].rgb, down = uFace[int(vTile.z)].rgb;
  float seam = smoothstep(.004, .012, abs(vY + .06));
  s.albedo = mix(down, up, step(-.06, vY)) * mix(.55, 1., seam) * vTile.w;
  s.emit = vec3(0.);
  s.rough = uSurface.x;
  s.coat = uSurface.y;
  among(s.p, s.n, vPlace.xyz, vec2(vTile.x, .475), vPlace.y + .33, vNear, s);
  outColor = finish(shade(s), vWorld);
}
`

export const DEPTH_FRAGMENT = /* glsl */ `
void main() {}
`

/** What is under the tiles, seen when they lift. */
export const FLOOR_VERTEX = /* glsl */ `
${FRAME}
out vec3 vWorld;
void main() {
  vec2 q = vec2(gl_VertexID & 1, gl_VertexID >> 1) * 2. - 1.;
  vWorld = vec3(uEye.x + q.x * 90., -.36, uEye.z + q.y * 90.);
  gl_Position = uViewProj * vec4(vWorld, 1.);
}
`
export const FLOOR_FRAGMENT = /* glsl */ `
${FRAME}
${LIGHT}
in vec3 vWorld;
out vec4 outColor;
void main() {
  outColor = finish(uGround.rgb * .10, vWorld);
}
`

export const BACKDROP_VERTEX = /* glsl */ `
${FRAME}
out vec2 vAt;
void main() {
  vAt = vec2(gl_VertexID == 1 ? 3. : -1., gl_VertexID == 2 ? 3. : -1.);
  gl_Position = vec4(vAt, 1., 1.);
}
`
export const BACKDROP_FRAGMENT = /* glsl */ `
${FRAME}
${LIGHT}
in vec2 vAt;
out vec4 outColor;
void main() {
  vec3 d = normalize(uRayZ.xyz + uRayX.xyz * vAt.x + uRayY.xyz * vAt.y);
  outColor = finish(sky(d.y), uEye.xyz + d * 400.);
}
`

/** Characters come from a sheet of distances: 16 a row, from the space on. */
export const GLYPHS = /* glsl */ `
uniform sampler2D uGlyphs;
const vec2 CELL = vec2(56., 96.);
const float EM = 64.;
const float ADVANCE = .6;
const float SPREAD = 8.;

/** Distance to the ink of one character, in ems, positive inside. x across it,
 * 0 to 1; y above the middle of a capital. px: size of a pixel in ems. */
float inkOf(float x, float y, uint c, float px) {
  if (c <= 32u || abs(y) > .62) return -1.;
  vec2 at = vec2((x - .5) * ADVANCE * EM, -y * EM) + CELL * .5;
  vec2 cell = vec2(float((c - 32u) % 16u), float((c - 32u) / 16u)) * CELL;
  float lod = clamp(log2(px * EM), 0., 3.);
  float d = textureLod(uGlyphs, (cell + at) / vec2(896., 576.), lod).r;
  return (d - .5) * 2. * SPREAD / EM;
}

/** The same for a line of text. p from its middle, in ems. */
float ink(vec2 p, uvec4 text, float count, float px) {
  float x = p.x / ADVANCE + count * .5;
  if (x < 0. || x >= count) return -1.;
  int i = int(x);
  return inkOf(fract(x), p.y, (text[i >> 2] >> uint(8 * (i & 3))) & 255u, px);
}
`

/** Tiles with something to say: moved, turned and written on one by one. */
export const TILE_VERTEX = /* glsl */ `
${FRAME}
layout(location = 0) in vec3 aCorner;
layout(location = 1) in vec3 aNormal;
layout(location = 2) in vec4 iPlace;   // centre, glow
layout(location = 3) in vec4 iTurn;    // quaternion
layout(location = 4) in vec4 iHalf;    // half size, rounding
layout(location = 5) in vec4 iUp;      // colour of the upper side, coat
layout(location = 6) in vec4 iDown;    // colour of the lower side, seam height
layout(location = 7) in vec4 iInk;     // colour of the writing, its strength
layout(location = 8) in vec4 iNear;    // tops of the neighbours
layout(location = 9) in vec4 iSizes;   // ems: top, bottom, front; height of the front line
layout(location = 10) in vec4 iCounts; // characters: top, bottom, front; engraving
layout(location = 11) in uvec4 iTop;
layout(location = 12) in uvec4 iBottom;
layout(location = 13) in uvec4 iFront;
vec3 turn(vec4 q, vec3 v) { return v + 2. * cross(q.xyz, cross(q.xyz, v) + q.w * v); }
#ifdef DEPTH
uniform mat4 uLight;
void main() {
  vec3 q = aCorner * (iHalf.xyz - iHalf.w) + aNormal * iHalf.w;
  gl_Position = uLight * vec4(turn(iTurn, q) + iPlace.xyz, 1.);
}
#else
out vec3 vWorld;
out vec3 vNormal;
out vec3 vAt;
out vec3 vFace;
flat out vec4 vPlace, vTurn, vHalf, vUp, vDown, vInk, vNear, vSizes, vCounts;
flat out uvec4 vTop, vBottom, vFront;
void main() {
  vAt = aCorner * (iHalf.xyz - iHalf.w) + aNormal * iHalf.w;
  vFace = aNormal;
  vWorld = turn(iTurn, vAt) + iPlace.xyz;
  vNormal = turn(iTurn, aNormal);
  vPlace = iPlace; vTurn = iTurn; vHalf = iHalf; vUp = iUp; vDown = iDown; vInk = iInk;
  vNear = iNear; vSizes = iSizes; vCounts = iCounts;
  vTop = iTop; vBottom = iBottom; vFront = iFront;
  gl_Position = uViewProj * vec4(vWorld, 1.);
}
#endif
`

export const TILE_FRAGMENT = /* glsl */ `
${FRAME}
${LIGHT}
${TILES}
${GLYPHS}
#ifdef SCREEN
uniform sampler2D uScreenA;
uniform sampler2D uScreenB;
/** The light that the last pass turns into this colour: neutral() backwards.
 * White stops a little short of white, which would take endless light. */
vec3 unmapped(vec3 c) {
  const float start = .8 - .04, fade = .15, d = 1. - start;
  float peak = min(max(c.r, max(c.g, c.b)), .965);
  if (peak > start) {
    c *= peak / max(c.r, max(c.g, c.b));
    float was = d * d / (1. - peak) - d + start;
    c = c * (fade * (was - peak) + 1.) - fade * (was - peak) * peak;
    c *= was / peak;
  }
  float low = min(c.r, min(c.g, c.b));
  float x = sqrt(max(low, 0.) / 6.25);
  return max(c + (low < .04 ? x - 6.25 * x * x : .04), 0.);
}
#endif
in vec3 vWorld;
in vec3 vNormal;
in vec3 vAt;
in vec3 vFace;
flat in vec4 vPlace, vTurn, vHalf, vUp, vDown, vInk, vNear, vSizes, vCounts;
flat in uvec4 vTop, vBottom, vFront;
out vec4 outColor;
vec3 turn(vec4 q, vec3 v) { return v + 2. * cross(q.xyz, cross(q.xyz, v) + q.w * v); }
void main() {
  Surface s;
  s.p = vWorld;
  vec3 n = normalize(vNormal);
  vec3 face = normalize(vFace);
  float seam = smoothstep(.004, .012, abs(vAt.y - vDown.w));
  vec3 color = mix(vDown.rgb, vUp.rgb, step(vDown.w, vAt.y)) * mix(.7, 1., seam);

  // Which side is written on, and which way is up on it.
  vec2 at = vec2(0.);
  vec3 across = vec3(1., 0., 0.), along = vec3(0.);
  float em = 0., count = 0.;
  uvec4 text = uvec4(0u);
  if (face.y > .8) { text = vTop; em = vSizes.x; count = vCounts.x; at = vec2(vAt.x, -vAt.z); along = vec3(0., 0., -1.); }
  else if (face.y < -.8) { text = vBottom; em = vSizes.y; count = vCounts.y; at = vec2(vAt.x, vAt.z); along = vec3(0., 0., 1.); }
  else if (abs(face.z) > .8) {
    text = vFront; em = vSizes.z; count = vCounts.z;
    float side = sign(face.z);
    at = vec2(vAt.x, vAt.y * side - vSizes.w);
    along = vec3(0., side, 0.);
  }
  float written = 0.;
  if (count > 0. && em > 0.) {
    vec2 p = at / em;
    float px = max(length(dFdx(p)), length(dFdy(p)));
    float d = ink(p, text, count, px);
    written = clamp(d / max(px, 1e-4) + .5, 0., 1.);
    // Cut into the face: the wall of the cut leans by the slope of the distance.
    if (vCounts.w > 0. && px < .05 && d > -.06) {
      float h = .012;
      vec2 g = vec2(ink(p + vec2(h, 0.), text, count, px) - d, ink(p + vec2(0., h), text, count, px) - d) / h;
      float wall = smoothstep(.035, .0, abs(d - .012));
      n = normalize(n - turn(vTurn, across * g.x + along * g.y) * wall * vCounts.w);
    }
  }

  s.n = n;
  vec3 v = normalize(uEye.xyz - vWorld);
  s.albedo = mix(color, vInk.rgb, written * min(vInk.w, 1.));
  // Lit from inside: fuller where you look straight in, less at the edges.
  float heart = mix(.62, 1., pow(max(dot(n, v), 0.), .7));
  s.emit = uGlowColor.rgb * vPlace.w * heart * color * mix(1., .045, written) + vInk.rgb * written * max(vInk.w - 1., 0.);
  s.rough = mix(uSurface.x, .5, written);
  s.coat = vUp.w * (1. - .85 * written);
  among(s.p, s.n, vPlace.xyz, vHalf.xz, vPlace.y + vHalf.y, vNear, s);
  // Down among its neighbours a lit tile is dark: no slivers in the gaps.
  vec4 facing = max(vec4(-n.x, n.x, -n.z, n.z), 0.);
  s.emit *= 1. - .92 * smoothstep(-.03, .09, dot(facing * facing, vNear - vWorld.y));
#ifdef SCREEN
  if (abs(face.z) > .8) {
    vec2 uv = vec2(vAt.x, -vAt.y * sign(face.z)) / (vHalf.xy * 2.) + .5;
    vec3 shot = face.z > 0. ? texture(uScreenA, uv).rgb : texture(uScreenB, uv).rgb;
    // A lit screen, not paint: its colours are its own.
    outColor = finish(unmapped(shot) / uSkyLow.w + shade(s) * .012, vWorld);
    return;
  }
#endif
  outColor = finish(shade(s), vWorld);
}
`

/** Threads: a tube bent along a curve, with an arrowhead. */
export const THREAD_VERTEX = /* glsl */ `
${FRAME}
layout(location = 0) in vec4 aRing;   // along, cos, sin, part
layout(location = 1) in vec4 iA;      // start, thickness
layout(location = 2) in vec4 iB;      // first handle, from
layout(location = 3) in vec4 iC;      // second handle, to
layout(location = 4) in vec4 iD;      // end, size of the head
layout(location = 5) in vec4 iColor;  // colour, glow
#ifdef DEPTH
uniform mat4 uLight;
#else
out vec3 vWorld;
out vec3 vNormal;
flat out vec4 vColor;
#endif
vec3 curve(float t) {
  float s = 1. - t;
  return s * s * s * iA.xyz + 3. * s * s * t * iB.xyz + 3. * s * t * t * iC.xyz + t * t * t * iD.xyz;
}
vec3 tangent(float t) {
  float s = 1. - t;
  return 3. * s * s * (iB.xyz - iA.xyz) + 6. * s * t * (iC.xyz - iB.xyz) + 3. * t * t * (iD.xyz - iC.xyz);
}
void main() {
  float from = iB.w, to = max(iC.w, from + 1e-4);
  vec3 dir = tangent(to);
  float speed = max(length(dir), 1e-3);
  float head = min(iD.w * 2.4, speed * (to - from) * .8);
  float neck = to - head / speed;
  float t = aRing.w > .5 ? neck : mix(from, neck, aRing.x);
  vec3 at = curve(t);
  vec3 forward = aRing.w > .5 ? normalize(curve(to) - curve(neck) + dir * 1e-4) : normalize(tangent(t));
  vec3 flat_ = iD.xyz - iA.xyz;
  vec3 side = normalize(cross(vec3(0., 1., 0.), flat_ + vec3(1e-4, 0., 0.)));
  side = normalize(side - forward * dot(side, forward));
  vec3 up = cross(forward, side);
  vec3 out_ = side * aRing.y + up * aRing.z;
  float r = iA.w;
  vec3 n = out_;
  float wide = iD.w * smoothstep(0., .3, head);
  if (aRing.w > .5) {
    if (aRing.w < 1.5) { r = 0.; n = -forward; }
    else if (aRing.w < 2.5) { r = wide; n = -forward; }
    else {
      n = normalize(out_ + forward * .42);
      if (aRing.w < 3.5) r = wide;
      else { r = 0.; at = curve(to); }
    }
  }
  vec3 p = at + out_ * r;
#ifdef DEPTH
  gl_Position = uLight * vec4(p, 1.);
#else
  vWorld = p;
  vNormal = n;
  vColor = iColor;
  gl_Position = uViewProj * vec4(p, 1.);
#endif
}
`
export const THREAD_FRAGMENT = /* glsl */ `
${FRAME}
${LIGHT}
in vec3 vWorld;
in vec3 vNormal;
flat in vec4 vColor;
out vec4 outColor;
void main() {
  Surface s;
  s.p = vWorld;
  s.n = normalize(vNormal);
  s.albedo = vColor.rgb * (1. - min(vColor.w, 1.));
  vec3 v = normalize(uEye.xyz - vWorld);
  float nv = max(dot(s.n, v), 0.);
  // White-hot in the middle, its own colour at the rim.
  s.emit = mix(uThreadColor.rgb, vec3(dot(uThreadColor.rgb, vec3(.4))) + uThreadColor.rgb * .8, nv * nv * .55) * vColor.w;
  s.open = .5 + .5 * s.n.y;
  s.bounce = .5 - .5 * s.n.y;
  s.key = 1.;
  s.rough = .32;
  s.coat = 1. - min(vColor.w, 1.);
  outColor = finish(shade(s), vWorld);
}
`

/** One layer of the light of the threads. Every pixel of the field looks it up
 * instead of asking each piece of each thread. */
export const VOLUME_FRAGMENT = /* glsl */ `
${FRAME}
${HEIGHTS}
uniform float uLayer;
in vec2 vUv;
out vec4 outColor;
void main() {
  vec2 q = vUv * 2. - 1.;
  q /= 1. - abs(q);
  vec3 p = vec3(uSpread.x + q.x * uSpread.z, LOWEST + uLayer * BETWEEN, uSpread.y + q.y * uSpread.w);
  vec4 sum = vec4(0.);
  for (int i = 0; i + 1 < int(uCounts.x); i++) {
    vec3 m = (uLine[i].xyz + uLine[i + 1].xyz) * .5 - p;
    float l = max(dot(m, m), 1e-6);
    sum += uLine[i].w / (l + .12) * vec4(m * inversesqrt(l), 1.);
  }
  outColor = sum;
}
`

const SCREEN_VERTEX = /* glsl */ `
out vec2 vUv;
void main() {
  vUv = vec2(gl_VertexID == 1 ? 2. : 0., gl_VertexID == 2 ? 2. : 0.);
  gl_Position = vec4(vUv * 2. - 1., 0., 1.);
}
`
export { SCREEN_VERTEX }

/** Reads a picture of which only a part is in use. */
const FROM = /* glsl */ `
uniform sampler2D uFrom;
uniform vec4 uFromPart;  // the share in use, and the middle of its last pixel
vec4 from(vec2 at) { return texture(uFrom, min(at, uFromPart.zw)); }
`

/** Half size, for the lens blur: colour with its blur. */
export const HALVE_FRAGMENT = /* glsl */ `
${FROM}
in vec2 vUv;
out vec4 outColor;
void main() {
  vec2 at = vUv * uFromPart.xy, t = .5 / vec2(textureSize(uFrom, 0));
  outColor = (from(at + t * vec2(-1., -1.)) + from(at + t * vec2(1., -1.)) + from(at + t * vec2(-1., 1.)) + from(at + t)) * .25;
}
`

/** The lens: gathers from a disc the size of each point's own blur. */
export const LENS_FRAGMENT = /* glsl */ `
${FROM}
uniform float uMax;  // widest blur, in pixels of this picture
in vec2 vUv;
out vec4 outColor;
void main() {
  vec2 at = vUv * uFromPart.xy, px = 1. / vec2(textureSize(uFrom, 0));
  vec4 here = from(at);
  float own = abs(here.a * 2. - 1.) * uMax;
  vec3 sum = here.rgb;
  float weight = 1., wide = own;
  float a = 0.;
  for (int i = 1; i <= 40; i++) {
    float r = sqrt(float(i) / 40.) * uMax;
    a += 2.39996323;
    vec4 s = from(at + vec2(cos(a), sin(a)) * r * px);
    float c = abs(s.a * 2. - 1.) * uMax;
    // What is further away does not spill over what is nearer.
    if (s.a < here.a) c = min(c, own);
    float w = smoothstep(r - 1., r + 1., c);
    sum += s.rgb * w;
    weight += w;
    wide = max(wide, c * w);
  }
  outColor = vec4(sum / weight, clamp(wide / uMax, 0., 1.));
}
`

/** Light spilling over in the lens, a level at a time. */
export const BLOOM_DOWN_FRAGMENT = /* glsl */ `
${FROM}
uniform float uFirst;
in vec2 vUv;
out vec4 outColor;
void main() {
  vec2 at = vUv * uFromPart.xy, t = 1. / vec2(textureSize(uFrom, 0));
  vec3 c = vec3(0.);
  for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
    vec3 s = from(at + vec2(x, y) * t).rgb;
    float w = (x == 0 ? 2. : 1.) * (y == 0 ? 2. : 1.) / 16.;
    if (uFirst > 0.) s = max(s - .8, 0.) / (1. + max(s.r, max(s.g, s.b)) * .08);
    c += s * w;
  }
  outColor = vec4(c, 1.);
}
`
export const BLOOM_UP_FRAGMENT = /* glsl */ `
${FROM}
uniform float uGain;
in vec2 vUv;
out vec4 outColor;
void main() {
  vec2 at = vUv * uFromPart.xy, t = 1. / vec2(textureSize(uFrom, 0));
  vec3 c = vec3(0.);
  for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
    float w = (x == 0 ? 2. : 1.) * (y == 0 ? 2. : 1.) / 16.;
    c += from(at + vec2(x, y) * t).rgb * w;
  }
  outColor = vec4(c * uGain, 1.);
}
`

export const COPY_FRAGMENT = /* glsl */ `
${FROM}
uniform float uGain;
in vec2 vUv;
out vec4 outColor;
void main() { outColor = from(vUv * uFromPart.xy) * uGain; }
`

/** Film: exposure, tone, vignette, a trace of grain. */
export const FINAL_FRAGMENT = /* glsl */ `
in vec2 vUv;
uniform sampler2D uSharp;
uniform sampler2D uSoft;
uniform sampler2D uBloom;
uniform vec4 uSharpPart, uSoftPart, uBloomPart;
vec4 read(sampler2D from, vec4 part) { return texture(from, min(vUv * part.xy, part.zw)); }
uniform vec4 uGrade;   // exposure, vignette, bloom, grain
uniform vec4 uMixes;   // widest blur in pixels, seed
out vec4 outColor;

/** Khronos PBR neutral: keeps hues where the tiles need them. */
vec3 neutral(vec3 c) {
  const float start = .8 - .04, fade = .15;
  float x = min(c.r, min(c.g, c.b));
  c -= x < .08 ? x - 6.25 * x * x : .04;
  float peak = max(c.r, max(c.g, c.b));
  if (peak < start) return c;
  float d = 1. - start;
  float top = 1. - d * d / (peak + d - start);
  c *= top / peak;
  return mix(vec3(top), c, 1. / (fade * (peak - top) + 1.));
}
float noise(vec2 p) {
  vec3 q = fract(vec3(p.xyx) * .1031);
  q += dot(q, q.yzx + 33.33);
  return fract((q.x + q.y) * q.z);
}
void main() {
  vec4 sharp = read(uSharp, uSharpPart);
  vec3 c = sharp.rgb;
  if (uMixes.x > 0.) {
    vec4 soft = read(uSoft, uSoftPart);
    float blur = max(abs(sharp.a * 2. - 1.), soft.a) * uMixes.x;
    c = mix(c, soft.rgb, smoothstep(.6, 2.2, blur));
  }
  if (uGrade.z > 0.) c += read(uBloom, uBloomPart).rgb * uGrade.z;
  vec2 q = vUv - .5;
  c *= uGrade.x * (1. - uGrade.y * smoothstep(.12, .85, dot(q, q) * 1.7));
  c = neutral(c);
  c = mix(c * 12.92, 1.055 * pow(max(c, vec3(0.)), vec3(1. / 2.4)) - .055, step(.0031308, c));
  float g = noise(gl_FragCoord.xy + uMixes.y) + noise(gl_FragCoord.xy + 71.7 + uMixes.y) - 1.;
  c += g * (uGrade.w + 1. / 255.) * .5;
  outColor = vec4(c, 1.);
}
`
