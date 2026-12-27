// Port of src/effect/shaders.ts (GLSL ES 3.00) for the native export renderer (see render.rs).
// Everything keeps the GL convention: v = 0 is the bottom of the picture and texture row 0 holds it. wgpu's screen
// origin is top-left, so the vertex shader draws the quad upside down (the same thing ANGLE does under WebGL), which also
// makes the rasteriser interpolate `uv` the way the preview does.

struct VOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VOut {
  // triangle strip: (-1,-1) (1,-1) (-1,1) (1,1), like the quad of the WebGL renderer
  let p = vec2<f32>(f32(vi & 1u) * 2.0 - 1.0, f32((vi >> 1u) & 1u) * 2.0 - 1.0);
  var o: VOut;
  o.pos = vec4<f32>(p.x, -p.y, 0.0, 1.0);
  o.uv = p * 0.5 + 0.5;
  return o;
}

@group(0) @binding(1) var samp: sampler;

fn tx(t: texture_2d<f32>, uv: vec2<f32>) -> vec4<f32> {
  return textureSampleLevel(t, samp, uv, 0.0);
}

fn hue(c: vec3<f32>, a: f32) -> vec3<f32> {
  let s = sin(a);
  let co = cos(a);
  // columns of the GLSL mat3; `c * m` is a dot product with each column
  let c0 = vec3<f32>(0.299 + 0.701 * co + 0.168 * s, 0.587 - 0.587 * co + 0.330 * s, 0.114 - 0.114 * co - 0.497 * s);
  let c1 = vec3<f32>(0.299 - 0.299 * co - 0.328 * s, 0.587 + 0.413 * co + 0.035 * s, 0.114 - 0.114 * co + 0.292 * s);
  let c2 = vec3<f32>(0.299 - 0.300 * co + 1.250 * s, 0.587 - 0.588 * co - 1.050 * s, 0.114 + 0.886 * co - 0.203 * s);
  return clamp(vec3<f32>(dot(c, c0), dot(c, c1), dot(c, c2)), vec3<f32>(0.0), vec3<f32>(1.0));
}

const LUMA = vec3<f32>(0.299, 0.587, 0.114);

//#BLUR
// Separable gaussian; wobble warps the sampling coords in the horizontal pass.
struct U {
  dir: vec2<f32>,
  sigma: f32,
  time: f32,
  wobble: f32,
  wobble_freq: f32,
  p0: f32,
  p1: f32,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(2) var tex: texture_2d<f32>;

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
  var p = v.uv;
  if (u.wobble > 0.0) {
    p += u.wobble * 0.004 * vec2<f32>(
      sin(v.uv.y * 9.0 * u.wobble_freq + u.time * 1.3) + sin(v.uv.y * 23.0 + u.time * 0.7),
      cos(v.uv.x * 11.0 * u.wobble_freq + u.time * 1.1) + cos(v.uv.x * 19.0 - u.time * 0.9));
  }
  if (u.sigma < 0.05) { return tx(tex, p); }
  let step_ = u.sigma * 2.5 / 24.0;
  var sum = vec4<f32>(0.0);
  var wsum = 0.0;
  for (var i = -24; i <= 24; i++) {
    let o = f32(i) * step_;
    let w = exp(-0.5 * (o * o) / (u.sigma * u.sigma));
    sum += tx(tex, p + u.dir * o) * w;
    wsum += w;
  }
  return sum / wsum;
}

//#SHAPE
struct U {
  threshold: f32,
  softness: f32,
  hardness: f32,
  contrast: f32,
  midpoint: f32,
  gamma: f32,
  saturation: f32,
  hue_shift: f32,
  color_keep: f32,
  amount: f32,
  p0: f32,
  p1: f32,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(2) var tex: texture_2d<f32>;

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
  let c = tx(tex, v.uv).rgb;
  let L = dot(c, LUMA);
  let Lg = pow(clamp(L, 0.0, 1.0), 1.0 / u.gamma);
  var curve = clamp((Lg - u.midpoint) * u.contrast + 0.5, 0.0, 1.0);
  curve = curve * curve * (3.0 - 2.0 * curve);
  let blob = smoothstep(u.threshold - u.softness, u.threshold + u.softness, Lg);
  var Lf = mix(curve, blob, u.hardness);
  Lf = mix(L, Lf, u.amount);
  var col = c * (Lf / max(L, 0.02));
  let gray = vec3<f32>(Lf);
  col = mix(gray, col, u.color_keep);
  col = mix(vec3<f32>(dot(col, LUMA)), col, u.saturation);
  col = hue(col, radians(u.hue_shift));
  return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

//#TEMPORAL
struct U {
  mix_prev: f32,
  p0: f32,
  p1: f32,
  p2: f32,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(2) var cur: texture_2d<f32>;
@group(0) @binding(3) var prev: texture_2d<f32>;

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
  return mix(tx(cur, v.uv), tx(prev, v.uv), u.mix_prev);
}

//#BLIT
struct U {
  split: f32,
  grain: f32,
  grain_size: f32,
  time: f32,
  duotone: f32,
  p0: f32,
  p1: f32,
  p2: f32,
  duo_dark: vec4<f32>,
  duo_mid: vec4<f32>,
  duo_light: vec4<f32>,
  res: vec2<f32>,
  p3: f32,
  p4: f32,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(2) var tex: texture_2d<f32>;
@group(0) @binding(3) var orig: texture_2d<f32>;

fn hash(p0: vec2<f32>) -> f32 {
  var p = fract(p0 * vec2<f32>(123.34, 456.21));
  p += vec2<f32>(dot(p, p + vec2<f32>(45.32)));
  return fract(p.x * p.y);
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
  var fx = tx(tex, v.uv).rgb;
  if (u.duotone > 0.0) {
    let l = dot(fx, LUMA);
    let duo = select(mix(u.duo_mid.rgb, u.duo_light.rgb, l * 2.0 - 1.0), mix(u.duo_dark.rgb, u.duo_mid.rgb, l * 2.0), l < 0.5);
    fx = mix(fx, duo, u.duotone);
  }
  let g = floor(v.uv * u.res * (1.0 / u.grain_size));
  fx += vec3<f32>((hash(g + vec2<f32>(fract(u.time) * 100.0)) - 0.5) * u.grain * 2.0);
  let o = tx(orig, v.uv).rgb;
  let c = select(fx, o, v.uv.x < u.split);
  return vec4<f32>(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

//#TRAIL
// Accumulates held frames into a persistent trail buffer. Runs once per held frame, not per display frame.
struct U {
  decay: f32,
  mode: f32,
  zoom: f32,
  smear: f32,
  hue_step: f32,
  reset: f32,
  p0: f32,
  p1: f32,
  drift: vec2<f32>,
  texel: vec2<f32>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(2) var cur: texture_2d<f32>;
@group(0) @binding(3) var prev: texture_2d<f32>;

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
  let H = tx(cur, v.uv).rgb;
  if (u.reset > 0.5) { return vec4<f32>(H, 1.0); }
  let p = (v.uv - 0.5) / u.zoom + 0.5 - u.drift;
  let o = u.texel * u.smear;
  var P = tx(prev, p).rgb * 0.4
        + tx(prev, p + vec2<f32>(o.x, 0.0)).rgb * 0.15
        + tx(prev, p - vec2<f32>(o.x, 0.0)).rgb * 0.15
        + tx(prev, p + vec2<f32>(0.0, o.y)).rgb * 0.15
        + tx(prev, p - vec2<f32>(0.0, o.y)).rgb * 0.15;
  P = hue(P, radians(u.hue_step));
  let blend = mix(H, P, u.decay);
  let light = max(H, P * u.decay);
  let dark = min(H, vec3<f32>(1.0) - (vec3<f32>(1.0) - P) * u.decay);
  let c = select(mix(blend, dark, -u.mode), mix(blend, light, u.mode), u.mode >= 0.0);
  return vec4<f32>(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
