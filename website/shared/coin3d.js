/* The hero object of both landing pages and of the desktop wallet: a Bloch sphere, the
   standard picture of one qubit. Own code on the small WebGL layer in gl.js.

   The scene: a thin glass sphere with a latitude and longitude wireframe, its equator and the
   |0> and |1> poles marked, and the state vector from the centre to the surface. The vector
   precesses slowly about the vertical axis (one turn in 26 s) and nods a little (41 s), the
   motion of a spin in a steady field; a thin trail shows the last 9 seconds of its path. The
   QUBIQOIN mark sits at the centre, facing the reader, never turned or stretched, at no less
   than 16 px, and with its clear space kept free of every line. Behind the sphere a faint
   lattice of points (a nod to the lattice signatures, ML-DSA).

   Everything is drawn by ONE triangle that covers the canvas: the fragment shader works out
   the sphere, the lines and the mark analytically for each pixel, with its own anti-aliasing.
   So there is one draw call per frame, one 24-byte buffer, and no depth buffer.

   What a visitor gets:
     * desktop, effects on: the vector precesses, the view leans a little towards the pointer;
       at most about 60 drawings a second, none while the canvas is off screen or the tab hidden;
     * prefers-reduced-motion, effects off (data-fx="low"), no WebGL, or a screen narrower than
       760 px: no context is created and the canvas stays hidden. The still picture already in
       the page stays: the same
       sphere at the moment the motion starts, drawn as SVG by website/bloch.py at build time
       (and by ui/coin.js in the wallet). The numbers in BLOCH below are shared with those two:
       change them together.

   The slot has a fixed size in CSS, so nothing shifts when the canvas appears; the still
   picture is hidden only after a frame has really been drawn. */
import { start, fit, loop, token, fx } from "./gl.js";

export const BLOCH = {
  elevation: 0.3,           // the view is raised this far above the equator (radians)
  theta: 0.7,               // polar angle of the state vector at rest (radians from |0>); with the nod and the
  nutation: 0.12,           // pointer's lean it stays 0.3 rad or more off the line of sight, so its tip never reaches the mark
  nutationMs: 41000,
  phi0: 0.9,                // azimuth at the start
  precessionMs: 26000,      // one turn about the vertical axis
  trail: 32,                // points of the trail, and the time between them
  trailStepMs: 300,
  radius: 0.34,             // sphere radius as a fraction of the slot, with the |0> |1> labels
  radiusSmall: 0.42,        // in small slots (the wallet), where the labels would be too small to read
  mark: 0.24,               // width of the mark artwork (56 of its 64 units) as a fraction of the radius
  markMinPx: 16,            // the mark's minimum size on screen
  clearUnits: 51.6,         // clear space around the mark, from its centre: its farthest point (39.6) + one ring stroke (12)
  latticeEdge: 0.48,        // the lattice has faded out at this distance from the centre (fraction of the slot): inside the square
};

/* Strength of each layer, per theme. site.css and the wallet's ui/coin.js carry the same numbers for the still picture. */
export const STRENGTH = {
  // [body, outline, near grid, far grid], [near equator, far equator, rim, lattice], [shadow, -, highlight, lift], [trail, plane, axis, -]
  light: [[0.06, 0.56, 0.34, 0.1], [0.62, 0.2, 0.28, 0.24], [0.11, 0, 0.9, 0.3], [0.95, 0.04, 0.32, 0]],
  dark: [[0.14, 0.5, 0.38, 0.1], [0.7, 0.24, 0.62, 0.3], [0.14, 0, 0.7, 0.4], [1, 0.06, 0.36, 0]],
};

const VERT = `
attribute vec2 aPos;
void main() { gl_Position = vec4(aPos, 0.0, 1.0); }`;

const FRAG = `
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
uniform vec2 uC; uniform float uR, uPx, uMk, uClr, uKet, uOut;
uniform mat3 uV;
uniform vec3 uTip, uFoot, uN, uS;
uniform vec3 uTr[32];
uniform vec2 uLat;
uniform vec4 uA, uB, uD, uE;
uniform vec3 cInk, cVec, cMut, cMark, cHi, cShade, cLift;

vec4 acc;
void over(vec3 c, float a) { a = clamp(a, 0.0, 1.0); acc = vec4(c * a, a) + acc * (1.0 - a); }
float seg(vec2 p, vec2 a, vec2 b, out float h) {
  vec2 pa = p - a, ba = b - a;
  h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-9), 0.0, 1.0);
  return length(pa - ba * h);
}
// coverage of a line w device px wide at a distance of d device px
float ink(float d, float w) { return min(w, 1.0) * clamp(0.5 * max(w, 1.0) + 0.5 - d, 0.0, 1.0); }

const float ST = 0.52359878;     // pi / 6 between grid lines
vec2 grid(vec3 p) {
  vec3 w = p * uV;               // view to world
  float lat = asin(clamp(w.z, -1.0, 1.0)), lon = atan(w.y, w.x);
  float cl = cos(lat), sl = sin(lat), co = cos(lon), so = sin(lon);
  float sn = length((uV * vec3(-sl * co, -sl * so, cl)).xy) * uR;   // px per radian across a latitude
  float se = length((uV * vec3(-so, co, 0.0)).xy) * uR;             // px per radian across a meridian
  float k = floor(lat / ST + 0.5);
  float dl = abs(lat - k * ST) * sn;
  float dm = abs(fract(lon / ST) - 0.5) * ST * cl * se;            // meridians half a step off the middle
  float lw = 0.85 * uPx;
  float g = max(abs(k) > 0.5 && abs(k) < 2.5 ? ink(dl, lw) : 0.0, ink(dm, lw) * smoothstep(0.29, 0.33, cl));   // meridians stop at 72 degrees
  return vec2(g, ink(abs(lat) * sn, 1.4 * uPx));
}

float box(vec2 p, float c, float h, float r) { vec2 d = abs(p - vec2(c)) - vec2(h - r); return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - r; }

float mark(vec2 m) {
  vec2 p = abs(m - vec2(30.0, 31.0));
  float h = dot(p, vec2(0.496, 0.868));
  float ring = max(max(p.x - 28.0, h - 26.5), -max(p.x - 14.0, h - 13.7));
  ring = max(ring, min(min(m.x,m.y) - 24.0, (13.0 - abs(m.x-m.y)) * 0.7071));
  float tail = max(max(max(25.0 - m.x, 25.0 - m.y), max(m.x - 62.0, m.y - 62.0)),
                   (abs(m.x-m.y) - 8.0) * 0.7071);
  return min(ring, tail);
}

// |0> and |1> as strokes, in units of the cap height: bar, digit, angle bracket
float ket(vec2 p, float one) {
  float h, d = seg(p, vec2(0.0, -0.22), vec2(0.0, 1.12), h);
  d = min(d, seg(p, vec2(1.0, 1.12), vec2(1.3, 0.45), h));
  d = min(d, seg(p, vec2(1.3, 0.45), vec2(1.0, -0.22), h));
  if (one > 0.5) {
    d = min(d, seg(p, vec2(0.52, 0.0), vec2(0.52, 1.0), h));
    d = min(d, seg(p, vec2(0.52, 1.0), vec2(0.3, 0.82), h));
    d = min(d, seg(p, vec2(0.3, 0.0), vec2(0.74, 0.0), h));
  } else {
    d = min(d, abs(seg(p, vec2(0.5, 0.27), vec2(0.5, 0.73), h) - 0.26));
  }
  return d;
}

float dashed(float along, float d, float w) {
  float m = fract(along / (6.0 * uPx));
  return ink(d, w) * clamp(min(m, 0.55 - m) * 6.0 * uPx + 0.5, 0.0, 1.0);
}

void main() {
  acc = vec4(0.0);
  vec2 q = (gl_FragCoord.xy - uC) / uR;
  float r2 = dot(q, q), r = sqrt(r2);
  float zf = sqrt(max(1.0 - r2, 0.0));
  float clr = smoothstep(uClr, uClr + 0.1, r);           // zero in the clear space of the mark
  float h;

  // the soft shadow under the sphere
  vec2 sd = (q - vec2(0.0, -1.36)) / vec2(0.6, 0.07);
  over(cShade, uD.x * exp(-1.6 * dot(sd, sd)));

  // the lattice behind it, bent a little by the glass near its edge
  vec2 ql = (r < 1.0 ? q * (1.0 + 0.1 * (1.0 - zf) * (1.0 - zf)) : q) - uLat;
  vec2 u = vec2((ql.x * 0.135 - ql.y * 0.06) / 0.02025, ql.y / 0.135);
  vec2 f = u - floor(u + 0.5);
  float dd = length(vec2(f.x * 0.15 + f.y * 0.06, f.y * 0.135)) * uR;
  // (outside the sphere only where the slot leaves a band wide enough for it to fade out softly)
  over(cInk, uB.w * ink(dd, 2.2 * uPx) * (r < 1.0 ? 0.5 * clr : smoothstep(uOut, 1.06, r) * smoothstep(1.15, 1.35, uOut)));

  if (r < 1.0 + 2.0 / uR) {
    float cov = clamp((1.0 - r) * uR + 0.5, 0.0, 1.0);
    float rim = 1.0 - zf;
    vec3 n = vec3(q, zf);
    float fz = smoothstep(0.02, 0.3, zf);

    // the glass, then the far side of the sphere seen through it
    over(cInk, cov * uA.x * (0.23 + 0.77 * rim * rim));
    vec2 gb = grid(vec3(q, -zf));
    over(cInk, cov * clr * fz * max(uA.w * gb.x, uB.y * gb.y));

    // the trail: one pass, split into the part on the far side and the part on the near side
    float tf = 0.0, tb = 0.0;
    for (int i = 0; i < 31; i++) {
      vec3 a = uTr[i], b = uTr[i + 1];
      float d = seg(q, a.xy, b.xy, h) * uR;
      float age = (float(i) + h) / 31.0;
      float c = ink(d, mix(2.4, 0.8, age) * uPx) * pow(1.0 - age, 1.3);
      if (mix(a.z, b.z, h) >= 0.0) tf = max(tf, c); else tb = max(tb, c);
    }
    over(cInk, cov * 0.6 * uE.x * tb);

    // the equatorial plane, the vertical axis, and the vector's projection onto the plane
    vec3 pn = uV * vec3(0.0, 0.0, 1.0);
    float t = -(pn.x * q.x + pn.y * q.y) / pn.z;
    over(cInk, uE.y * smoothstep(1.0, 0.985, length(vec3(q, t))));
    over(cMut, clr * uE.z * ink(seg(q, uS.xy, uN.xy, h) * uR, 0.8 * uPx));
    float d1 = seg(q, uTip.xy, uFoot.xy, h) * uR;
    float s1 = h * length(uFoot.xy - uTip.xy) * uR;
    float d2 = seg(q, vec2(0.0), uFoot.xy, h) * uR;
    float s2 = h * length(uFoot.xy) * uR;
    over(cMut, clr * 0.75 * max(dashed(s1, d1, 0.9 * uPx), dashed(s2, d2, 0.9 * uPx)));

    // the mark at the centre
    if (r < uClr) over(cMark, clamp(0.5 - mark(vec2(32.0 + q.x / uMk, 32.0 - q.y / uMk)) * uMk * uR, 0.0, 1.0));

    // the state vector, the near part of the trail, the state itself
    over(cVec, clr * ink(seg(q, vec2(0.0), uTip.xy, h) * uR, 1.7 * uPx));
    over(cInk, cov * uE.x * tf);
    float td = length(q - uTip.xy) * uR, far = uTip.z < 0.0 ? 0.6 : 1.0;
    over(cInk, far * 0.22 * exp(-td * td / (36.0 * uPx * uPx)));
    over(cVec, far * clamp(3.4 * uPx - td + 0.5, 0.0, 1.0));
    over(cHi, far * 0.9 * clamp(1.3 * uPx - td + 0.5, 0.0, 1.0));

    // the near side of the sphere, then the light on the glass
    vec2 gf = grid(n);
    over(cInk, cov * clr * fz * max(uA.z * gf.x, uB.x * gf.y));
    over(cInk, cov * uB.z * rim * rim * rim);
    // the light on the glass: a thin bright arc inside the upper left edge, a faint glow opposite
    vec2 dir = q / max(r, 1e-4);
    float e = (r - 0.925) / 0.03;
    over(cHi, cov * uD.z * smoothstep(0.55, 0.97, dot(dir, vec2(-0.6227, 0.7825))) * exp(-e * e));
    over(cLift, cov * uD.w * pow(rim, 5.0) * smoothstep(0.2, 0.9, dot(dir, vec2(0.6276, -0.7785))));
  }
  over(cInk, uA.y * ink(abs(r - 1.0) * uR, uPx));

  // the poles and their names
  over(cMut, ink(length(q - uN.xy) * uR, 4.0 * uPx) * (uN.z >= 0.0 ? 0.9 : 0.5));
  over(cMut, ink(length(q - uS.xy) * uR, 4.0 * uPx) * (uS.z >= 0.0 ? 0.9 : 0.5));
  if (uKet > 0.5) {
    const float KH = 0.085;
    vec2 c0 = vec2(uN.x, 1.17), c1 = vec2(uS.x, -1.17);
    if (length(q - c0) < 0.16) over(cMut, ink(ket((q - c0) / KH + vec2(0.65, 0.5), 0.0) * KH * uR, 1.15 * uPx));
    if (length(q - c1) < 0.16) over(cMut, ink(ket((q - c1) / KH + vec2(0.65, 0.5), 1.0) * KH * uR, 1.15 * uPx));
  }
  gl_FragColor = acc;
}`;

/* ---- the motion and the view, in plain numbers (also used by the tests) ---- */

/* The tip of the state vector at time t (ms after the start), in the Bloch frame: x towards
   the reader, y to the right, z up to |0>. */
export function tipAt(t) {
  const th = BLOCH.theta + BLOCH.nutation * Math.sin(2 * Math.PI * t / BLOCH.nutationMs);
  const ph = BLOCH.phi0 + 2 * Math.PI * t / BLOCH.precessionMs;
  return [Math.sin(th) * Math.cos(ph), Math.sin(th) * Math.sin(ph), Math.cos(th)];
}

const mul3 = (a, b) => {
  const r = new Array(9);
  for (let i = 0; i < 3; i++) for (let j = 0; j < 3; j++) r[i * 3 + j] = a[i * 3] * b[j] + a[i * 3 + 1] * b[3 + j] + a[i * 3 + 2] * b[6 + j];
  return r;
};

/* World to view (row-major 3 x 3): the Bloch frame, raised by the elevation, then turned by
   yaw and pitch (the pointer's lean). View: x right, y up, z towards the reader. */
export function viewMatrix(yaw = 0, pitch = 0) {
  const e = BLOCH.elevation + pitch, ce = Math.cos(e), se = Math.sin(e), cy = Math.cos(yaw), sy = Math.sin(yaw);
  const base = [0, 1, 0, 0, 0, 1, 1, 0, 0];
  return mul3([cy, 0, sy, 0, 1, 0, -sy, 0, cy], mul3([1, 0, 0, 0, ce, -se, 0, se, ce], base));
}

export const apply = (m, v) => [m[0] * v[0] + m[1] * v[1] + m[2] * v[2], m[3] * v[0] + m[4] * v[1] + m[5] * v[2], m[6] * v[0] + m[7] * v[1] + m[8] * v[2]];

/* ---- the live scene ---- */

function mount(slot) {
  const canvas = slot.querySelector("canvas");
  if (!canvas || !fx.animate()) return;      // effects off or reduced motion: the still picture, and no context at all
  if (!window.matchMedia("(min-width: 760px)").matches) return;      // phones keep the first screen for the action and the search
  const ctx = start(canvas, VERT, FRAG, { antialias: false, depth: false, stencil: false });
  if (!ctx) return;
  const { gl } = ctx;
  ctx.bind(ctx.buffer(new Float32Array([-1, -1, 3, -1, -1, 3]), [["aPos", 2]]));
  const U = {};
  for (const name of ["uC", "uR", "uPx", "uMk", "uClr", "uKet", "uOut", "uV", "uTip", "uFoot", "uN", "uS", "uTr", "uLat", "uA", "uB", "uD", "uE",
    "cInk", "cVec", "cMut", "cMark", "cHi", "cShade", "cLift"]) U[name] = ctx.u(name);

  const palette = () => {
    const onInk = slot.hasAttribute("data-on-ink");
    const dark = onInk || document.documentElement.getAttribute("data-theme") === "dark";
    const accent = onInk ? [1, 0.19, 0.275] : token("--accent", [0.85, 0.035, 0.153]);
    gl.uniform3fv(U.cInk, accent);
    gl.uniform3fv(U.cVec, onInk ? [1, 0.97, 0.98] : token("--text-primary", [0.05, 0.05, 0.06]));
    gl.uniform3fv(U.cMut, onInk ? [0.7, 0.68, 0.7] : token("--text-tertiary", [0.31, 0.39, 0.37]));
    gl.uniform3fv(U.cMark, dark ? [1, 0.19, 0.275] : [0.85, 0.035, 0.153]);
    gl.uniform3fv(U.cHi, token("--brand-white", [1, 1, 1]));
    gl.uniform3fv(U.cShade, dark ? accent : token("--text-primary", [0.05, 0.05, 0.06]));
    gl.uniform3fv(U.cLift, token("--brand-blue-light", [1, 0.19, 0.275]));
    const s = STRENGTH[dark ? "dark" : "light"];
    gl.uniform4fv(U.uA, s[0]); gl.uniform4fv(U.uB, s[1]); gl.uniform4fv(U.uD, s[2]); gl.uniform4fv(U.uE, s[3]);
  };
  const layout = () => {
    const cw = canvas.clientWidth || 1, dpr = canvas.width / cw;
    const kets = cw * BLOCH.radius >= 72;
    const frac = kets ? BLOCH.radius : BLOCH.radiusSmall;
    const R = frac * Math.min(canvas.width, canvas.height);
    const mk = Math.max(BLOCH.mark, BLOCH.markMinPx * dpr / R) / 56;
    gl.uniform2f(U.uC, canvas.width / 2, canvas.height / 2);
    gl.uniform1f(U.uR, R);
    gl.uniform1f(U.uPx, dpr);
    gl.uniform1f(U.uMk, mk);
    gl.uniform1f(U.uClr, mk * BLOCH.clearUnits);
    gl.uniform1f(U.uKet, kets ? 1 : 0);
    gl.uniform1f(U.uOut, BLOCH.latticeEdge / frac);
  };
  palette();
  gl.disable(gl.DEPTH_TEST);
  gl.disable(gl.BLEND);
  canvas.hidden = false;
  let drawn = false;      // the still picture stays until a frame has really been drawn (a tab opened in the background draws none)

  // The lean towards the pointer. The slot's position is read once per frame at most, and only after a move.
  let tx = 0, ty = 0, px = 0, py = 0, cx = 0, cy = 0, moved = false;
  if (window.matchMedia("(hover: hover) and (pointer: fine)").matches) {
    window.addEventListener("pointermove", (e) => { cx = e.clientX; cy = e.clientY; moved = true; }, { passive: true });
    document.documentElement.addEventListener("pointerleave", () => { tx = 0; ty = 0; }, { passive: true });
  }

  const trail = new Float32Array(BLOCH.trail * 3);
  const put = (name, v) => gl.uniform3f(U[name], v[0], v[1], v[2]);
  let t0 = -1, last = -1e9, prev = 0;
  const run = loop(canvas, (now) => {
    if (drawn && now - last < 13) return;      // at most about 60 drawings a second, also on faster displays (every 2nd frame at 120 Hz, every 4th at 240 Hz)
    if (t0 < 0) t0 = now;
    const dt = Math.min(100, now - (prev || now));
    prev = last = now;
    if (fit(canvas, gl) || !drawn) layout();
    if (moved) {
      moved = false;
      const r = canvas.getBoundingClientRect();
      tx = Math.max(-1, Math.min(1, (cx - (r.left + r.width / 2)) / (window.innerWidth / 2)));
      ty = Math.max(-1, Math.min(1, (cy - (r.top + r.height / 2)) / (window.innerHeight / 2)));
    }
    const k = 1 - Math.exp(-dt / 220);
    px += (tx - px) * k;
    py += (ty - py) * k;
    const yaw = px * 0.14, pitch = py * 0.1;
    const V = viewMatrix(yaw, pitch);
    const t = now - t0;
    for (let i = 0; i < BLOCH.trail; i++) trail.set(apply(V, tipAt(t - i * BLOCH.trailStepMs)), i * 3);
    const w = tipAt(t);
    gl.uniformMatrix3fv(U.uV, false, new Float32Array([V[0], V[3], V[6], V[1], V[4], V[7], V[2], V[5], V[8]]));
    put("uTip", apply(V, w));
    put("uFoot", apply(V, [w[0], w[1], 0]));
    put("uN", apply(V, [0, 0, 1]));
    put("uS", apply(V, [0, 0, -1]));
    gl.uniform3fv(U.uTr, trail);
    gl.uniform2f(U.uLat, -yaw * 0.35, pitch * 0.35);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    if (!drawn) { drawn = true; slot.classList.add("is-3d"); }
  });
  const observer = new MutationObserver(() => { palette(); run.kick(); });
  observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  observer.observe(slot, { attributes: true, attributeFilter: ["data-on-ink"] });
}

if (typeof document !== "undefined") document.querySelectorAll("[data-coin]").forEach(mount);
