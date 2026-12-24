const HUE_FN = `vec3 hue(vec3 c, float a) {
  float s = sin(a), co = cos(a);
  mat3 m = mat3(
    0.299 + 0.701*co + 0.168*s, 0.587 - 0.587*co + 0.330*s, 0.114 - 0.114*co - 0.497*s,
    0.299 - 0.299*co - 0.328*s, 0.587 + 0.413*co + 0.035*s, 0.114 - 0.114*co + 0.292*s,
    0.299 - 0.300*co + 1.250*s, 0.587 - 0.588*co - 1.050*s, 0.114 + 0.886*co - 0.203*s);
  return clamp(c * m, 0.0, 1.0);
}`

export const VERT = `#version 300 es
in vec2 pos;
out vec2 uv;
void main() {
  uv = pos * 0.5 + 0.5;
  gl_Position = vec4(pos, 0.0, 1.0);
}`

const HEAD = `#version 300 es
precision highp float;
in vec2 uv;
out vec4 outColor;
`

// Separable gaussian; wobble warps the sampling coords in the horizontal pass.
export const BLUR = HEAD + `
uniform sampler2D tex;
uniform vec2 dir;      // texel-space direction (1/w,0) or (0,1/h)
uniform float sigma;   // in pixels
uniform float time;
uniform float wobble;
uniform float wobbleFreq;
void main() {
  vec2 p = uv;
  if (wobble > 0.0) {
    p += wobble * 0.004 * vec2(
      sin(uv.y * 9.0 * wobbleFreq + time * 1.3) + sin(uv.y * 23.0 + time * 0.7),
      cos(uv.x * 11.0 * wobbleFreq + time * 1.1) + cos(uv.x * 19.0 - time * 0.9));
  }
  if (sigma < 0.05) { outColor = texture(tex, p); return; }
  const int N = 24;
  float step_ = sigma * 2.5 / float(N);
  vec4 sum = vec4(0.0);
  float wsum = 0.0;
  for (int i = -N; i <= N; i++) {
    float o = float(i) * step_;
    float w = exp(-0.5 * (o * o) / (sigma * sigma));
    sum += texture(tex, p + dir * o) * w;
    wsum += w;
  }
  outColor = sum / wsum;
}`

export const SHAPE = HEAD + `
uniform sampler2D tex;
uniform float threshold, softness, hardness, contrast, midpoint, gamma;
uniform float saturation, hueShift, colorKeep, amount;
${HUE_FN}
void main() {
  vec3 c = texture(tex, uv).rgb;
  float L = dot(c, vec3(0.299, 0.587, 0.114));
  float Lg = pow(clamp(L, 0.0, 1.0), 1.0 / gamma);
  float curve = clamp((Lg - midpoint) * contrast + 0.5, 0.0, 1.0);
  curve = curve * curve * (3.0 - 2.0 * curve);
  float blob = smoothstep(threshold - softness, threshold + softness, Lg);
  float Lf = mix(curve, blob, hardness);
  Lf = mix(L, Lf, amount);
  vec3 col = c * (Lf / max(L, 0.02));
  vec3 gray = vec3(Lf);
  col = mix(gray, col, colorKeep);
  col = mix(vec3(dot(col, vec3(0.299, 0.587, 0.114))), col, saturation);
  col = hue(col, radians(hueShift));
  outColor = vec4(clamp(col, 0.0, 1.0), 1.0);
}`

export const TEMPORAL = HEAD + `
uniform sampler2D cur, prev;
uniform float mixPrev;
void main() { outColor = mix(texture(cur, uv), texture(prev, uv), mixPrev); }`

export const BLIT = HEAD + `
uniform sampler2D tex, orig;
uniform float split;   // 0 = all effect, otherwise fraction of original on the left
uniform float grain, grainSize, time, duotone;
uniform vec3 duoDark, duoMid, duoLight;
uniform vec2 res;
float hash(vec2 p) {
  p = fract(p * vec2(123.34, 456.21));
  p += dot(p, p + 45.32);
  return fract(p.x * p.y);
}
void main() {
  vec3 fx = texture(tex, uv).rgb;
  if (duotone > 0.0) {
    float l = dot(fx, vec3(0.299, 0.587, 0.114));
    vec3 duo = l < 0.5 ? mix(duoDark, duoMid, l * 2.0) : mix(duoMid, duoLight, l * 2.0 - 1.0);
    fx = mix(fx, duo, duotone);
  }
  vec2 g = floor(uv * res / grainSize);
  fx += (hash(g + fract(time) * 100.0) - 0.5) * grain * 2.0;
  vec3 o = texture(orig, uv).rgb;
  vec3 c = uv.x < split ? o : fx;
  outColor = vec4(clamp(c, 0.0, 1.0), 1.0);
}`

// Accumulates held frames into a persistent trail buffer. Runs once per held frame, not per display frame.
export const TRAIL = HEAD + `
uniform sampler2D cur, prev;
uniform float decay, mode, zoom, smear, hueStep, reset;
uniform vec2 drift, texel;
${HUE_FN}
void main() {
  vec3 H = texture(cur, uv).rgb;
  if (reset > 0.5) { outColor = vec4(H, 1.0); return; }
  vec2 p = (uv - 0.5) / zoom + 0.5 - drift;
  vec2 o = texel * smear;
  vec3 P = texture(prev, p).rgb * 0.4
         + texture(prev, p + vec2(o.x, 0.0)).rgb * 0.15
         + texture(prev, p - vec2(o.x, 0.0)).rgb * 0.15
         + texture(prev, p + vec2(0.0, o.y)).rgb * 0.15
         + texture(prev, p - vec2(0.0, o.y)).rgb * 0.15;
  P = hue(P, radians(hueStep));
  vec3 blend = mix(H, P, decay);
  vec3 light = max(H, P * decay);
  vec3 dark = min(H, 1.0 - (1.0 - P) * decay);
  vec3 c = mode >= 0.0 ? mix(blend, light, mode) : mix(blend, dark, -mode);
  outColor = vec4(clamp(c, 0.0, 1.0), 1.0);
}`
