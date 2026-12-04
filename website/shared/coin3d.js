/* The coin in the hero of both landing pages: a disc with the Q monogram extruded on both
   faces, built here from the geometry of the brand mark (a rounded-square ring and a diagonal
   tail on a 64-unit grid). Own code on the small WebGL layer in gl.js.

   What a visitor gets:
     * desktop, effects on: the coin turns slowly and leans a little towards the pointer;
     * prefers-reduced-motion: the coin is drawn once and does not move;
     * effects off (data-fx="low"), no WebGL, or a screen narrower than 760 px: no canvas at
       all. The static coin that is already in the page (a CSS disc with the mark) stays.
   The slot has a fixed size in CSS, so nothing shifts when the canvas appears. */
import { start, fit, loop, M, token, fx } from "./gl.js";

const VERT = `
attribute vec3 aPos; attribute vec3 aNor; attribute vec3 aCol;
uniform mat4 uMVP; uniform mat3 uRot;
varying vec3 vN; varying vec3 vC;
void main() { vN = uRot * aNor; vC = aCol; gl_Position = uMVP * vec4(aPos, 1.0); }`;

const FRAG = `
precision mediump float;
varying vec3 vN; varying vec3 vC;
void main() {
  vec3 n = normalize(vN);
  vec3 key = normalize(vec3(-0.45, 0.65, 0.75));
  vec3 fill = normalize(vec3(0.7, -0.2, 0.5));
  float d = max(dot(n, key), 0.0) * 0.3 + max(dot(n, fill), 0.0) * 0.12;
  vec3 h = normalize(key + vec3(0.0, 0.0, 1.0));
  float s = pow(max(dot(n, h), 0.0), 40.0) * 0.22;
  float rim = pow(1.0 - abs(n.z), 3.0) * 0.1;
  gl_FragColor = vec4(min(vC * (0.74 + d) + vec3(s + rim), vec3(1.0)), 1.0);
}`;

const T = 0.085;       // half thickness of the disc
const E = 0.05;        // how far the monogram stands out of the face
const S = 0.58 / 32;   // mark units (64-unit grid) to coin units (radius 1)

function build(blue, white, edge) {
  const v = [];
  const tri = (a, b, c, n, col) => { for (const p of [a, b, c]) v.push(p[0], p[1], p[2], n[0], n[1], n[2], col[0], col[1], col[2]); };
  const quad = (a, b, c, d, n, col) => { tri(a, b, c, n, col); tri(a, c, d, n, col); };
  const mark = (x, y) => [(x - 32) * S, (32 - y) * S];

  // ---- the disc: face, a chamfer, and half of the edge
  const SEG = 72, RF = 0.93, zc = T - 0.035;
  for (let i = 0; i < SEG; i++) {
    const a0 = i / SEG * Math.PI * 2, a1 = (i + 1) / SEG * Math.PI * 2;
    const c0 = Math.cos(a0), s0 = Math.sin(a0), c1 = Math.cos(a1), s1 = Math.sin(a1), cm = Math.cos((a0 + a1) / 2), sm = Math.sin((a0 + a1) / 2);
    tri([0, 0, T], [RF * c0, RF * s0, T], [RF * c1, RF * s1, T], [0, 0, 1], blue);
    quad([RF * c0, RF * s0, T], [c0, s0, zc], [c1, s1, zc], [RF * c1, RF * s1, T], [cm * 0.45, sm * 0.45, 0.89], white);
    quad([c0, s0, zc], [c0, s0, 0], [c1, s1, 0], [c1, s1, zc], [cm, sm, 0], edge);
  }

  // ---- the ring of the Q: a strip between two rounded squares that share their corner centres
  const top = T + E, K = 10;
  const centres = [[36, 24, -90], [36, 36, 0], [24, 36, 90], [24, 24, 180]];
  const outer = [], inner = [];
  for (const [cx, cy, from] of centres) {
    for (let k = 0; k <= K; k++) {
      const a = (from + 90 * k / K) * Math.PI / 180;
      outer.push(mark(cx + 20 * Math.cos(a), cy + 20 * Math.sin(a)));
      inner.push(mark(cx + 8 * Math.cos(a), cy + 8 * Math.sin(a)));
    }
  }
  const wall = (p, q, out) => {             // a wall from the face up to the top of the mark
    let nx = q[1] - p[1], ny = -(q[0] - p[0]);
    const len = Math.hypot(nx, ny) || 1;
    nx = nx / len * out; ny = ny / len * out;
    quad([p[0], p[1], T], [q[0], q[1], T], [q[0], q[1], top], [p[0], p[1], top], [nx, ny, 0], white);
  };
  const N = outer.length;
  for (let i = 0; i < N; i++) {
    const j = (i + 1) % N;
    quad([outer[i][0], outer[i][1], top], [outer[j][0], outer[j][1], top], [inner[j][0], inner[j][1], top], [inner[i][0], inner[i][1], top], [0, 0, 1], white);
    wall(outer[i], outer[j], -1);
    wall(inner[i], inner[j], 1);
  }

  // ---- the tail: a convex hexagon
  const tail = [[36, 36], [44, 36], [60, 52], [60, 60], [52, 60], [36, 44]].map(([x, y]) => mark(x, y));
  for (let i = 1; i + 1 < tail.length; i++) tri([tail[0][0], tail[0][1], top], [tail[i][0], tail[i][1], top], [tail[i + 1][0], tail[i + 1][1], top], [0, 0, 1], white);
  for (let i = 0; i < tail.length; i++) wall(tail[i], tail[(i + 1) % tail.length], -1);

  // ---- the back is the front turned half a circle about the vertical axis
  const front = v.length;
  for (let i = 0; i < front; i += 9) v.push(-v[i], v[i + 1], -v[i + 2], -v[i + 3], v[i + 4], -v[i + 5], v[i + 6], v[i + 7], v[i + 8]);
  return new Float32Array(v);
}

function mount(slot) {
  const canvas = slot.querySelector("canvas");
  if (!canvas || !fx.allowed()) return;
  if (!window.matchMedia("(min-width: 760px)").matches) return;      // phones keep the first screen for the action and the price
  const blue = token("--brand-blue", [0.145, 0.388, 0.922]);      // the brand blue in both themes
  const ctx = start(canvas, VERT, FRAG);
  if (!ctx) return;
  const { gl } = ctx;
  const mesh = ctx.buffer(build(blue, [1, 1, 1], blue.map((c) => c * 0.42)), [["aPos", 3], ["aNor", 3], ["aCol", 3]]);
  gl.enable(gl.DEPTH_TEST);
  gl.clearColor(0, 0, 0, 0);
  canvas.hidden = false;
  let drawn = false;      // the static coin stays until a frame has really been drawn (a tab opened in the background draws none)

  let tx = 0, ty = 0, px = 0, py = 0;
  const moving = fx.animate();
  if (moving && window.matchMedia("(hover: hover) and (pointer: fine)").matches) {
    window.addEventListener("pointermove", (e) => {
      const r = canvas.getBoundingClientRect();
      tx = Math.max(-1, Math.min(1, (e.clientX - (r.left + r.width / 2)) / (window.innerWidth / 2)));
      ty = Math.max(-1, Math.min(1, (e.clientY - (r.top + r.height / 2)) / (window.innerHeight / 2)));
    }, { passive: true });
  }
  const t0 = performance.now();
  loop(canvas, (now) => {
    fit(canvas, gl);
    px += (tx - px) * 0.06;
    py += (ty - py) * 0.06;
    // a full turn about every 15 seconds, slower while a face is towards the reader and quicker past the edge
    const a = moving ? (now - t0) * 0.00042 : 0;
    const turn = a - 0.3 * Math.sin(2 * (a - 0.5));
    const rot = M.mul(M.rotX(-0.2 + py * 0.22), M.rotY(-0.5 + turn + px * 0.35));
    const proj = M.perspective(0.5, canvas.width / canvas.height, 0.1, 20);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.uniformMatrix4fv(ctx.u("uMVP"), false, M.mul(proj, M.mul(M.translate(0, 0, -4.7), rot)));
    gl.uniformMatrix3fv(ctx.u("uRot"), false, M.mat3(rot));
    ctx.bind(mesh);
    gl.drawArrays(gl.TRIANGLES, 0, mesh.count);
    if (!drawn) { drawn = true; slot.classList.add("is-3d"); }
  });
}

document.querySelectorAll("[data-coin]").forEach(mount);
