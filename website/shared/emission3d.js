/* The halving schedule as extruded bars: one pair of bars for each of the first eight eras.
   Front row: the block subsidy. Back row: the coins issued by the end of the era, towards
   the nominal cap. Both are linear, and every number comes from the page, where the build
   wrote it from the consensus specification. Nothing here is measured or estimated.

   When the API answers, the current height is marked: a pillar at the position of the tip
   inside its era, and a line of text. When it does not, nothing is marked, and the caption
   says so.

   Fallback: the isometric SVG the build drew stays in the page. It is replaced only when
   WebGL works, effects are on (data-fx is not "low") and the stage is wide enough, and only
   once the figure comes within 400 px of the screen. */
import { start, fit, loop, M, token, fx } from "./gl.js";
import { lastInfo } from "./site.js";

const VERT = `
attribute vec3 aPos; attribute vec3 aNor; attribute vec3 aCol;
uniform mat4 uMVP;
varying vec3 vN; varying vec3 vC;
void main() { vN = aNor; vC = aCol; gl_Position = uMVP * vec4(aPos, 1.0); }`;

const FRAG = `
precision mediump float;
varying vec3 vN; varying vec3 vC;
void main() {
  vec3 n = normalize(vN);
  float l = 0.62 + 0.38 * n.y + 0.14 * n.z - 0.1 * n.x;
  gl_FragColor = vec4(vC * l, 1.0);
}`;

const H = 3;            // height of the tallest bar
const W = 0.56;         // width and depth of a bar

function box(v, x, z, w, d, h, col) {
  const x0 = x - w / 2, x1 = x + w / 2, z0 = z - d / 2, z1 = z + d / 2;
  const quad = (a, b, c, e, n) => { for (const p of [a, b, c, a, c, e]) v.push(p[0], p[1], p[2], n[0], n[1], n[2], col[0], col[1], col[2]); };
  quad([x0, 0, z1], [x1, 0, z1], [x1, h, z1], [x0, h, z1], [0, 0, 1]);
  quad([x1, 0, z0], [x0, 0, z0], [x0, h, z0], [x1, h, z0], [0, 0, -1]);
  quad([x1, 0, z1], [x1, 0, z0], [x1, h, z0], [x1, h, z1], [1, 0, 0]);
  quad([x0, 0, z0], [x0, 0, z1], [x0, h, z1], [x0, h, z0], [-1, 0, 0]);
  quad([x0, h, z1], [x1, h, z1], [x1, h, z0], [x0, h, z0], [0, 1, 0]);
}

function fmtQbq(qubit, unit) {
  const whole = qubit / unit;
  const s = whole >= 100 ? whole.toFixed(0) : String(Number(whole.toPrecision(4)));
  const [int, frac] = s.split(".");
  return int.replace(/\B(?=(\d{3})+(?!\d))/g, ",") + (frac ? "." + frac : "");
}

function mount(fig) {
  const canvas = fig.querySelector("canvas"), labels = fig.querySelector(".em-labels"), stage = fig.querySelector(".em-stage");
  const stateEl = fig.querySelector("[data-em-state]");
  const unit = Number(fig.dataset.unit), cap = Number(fig.dataset.cap), interval = Number(fig.dataset.interval);
  const subsidy = (fig.dataset.subsidy || "").split(",").map(Number), total = (fig.dataset.total || "").split(",").map(Number);
  const n = subsidy.length;
  if (!canvas || !n || !(unit > 0) || !(cap > 0) || !(interval > 0)) return;

  /* The marked height: text always, the pillar only in 3D. */
  let info = null, mesh = null, ctx = null, run = null;
  const describe = () => {
    if (!stateEl) return;
    if (!info) { stateEl.textContent = "Schedule only: the bars are the consensus formula, and no current height is marked."; return; }
    const era = Math.floor(info.height / interval);
    stateEl.textContent = "Current height " + info.height.toLocaleString("en-US") + (info.network && info.network !== "mainnet" ? " (" + info.network + ")" : "") +
      ": era " + era + ", " + (info.height - era * interval).toLocaleString("en-US") + " of " + interval.toLocaleString("en-US") + " blocks into it.";
  };
  window.addEventListener("qbq-info", (e) => {
    const d = e.detail;
    info = d && Number.isSafeInteger(d.height) && d.height >= 0 ? { height: d.height, network: d.network } : null;
    describe();
    if (ctx) { rebuild(); run.kick(); }
  });

  const known = lastInfo();
  if (known && Number.isSafeInteger(known.height)) { info = { height: known.height, network: known.network }; describe(); }

  if (!fx.allowed() || stage.clientWidth < 600) return;
  ctx = start(canvas, VERT, FRAG);
  if (!ctx) { ctx = null; return; }
  const { gl } = ctx;
  const x = (i) => i - (n - 1) / 2;

  function rebuild() {
    const front = token("--accent", [0.15, 0.39, 0.92]), back = token("--chart-3", [0.12, 0.23, 0.54]);
    const floor = token("--line-disabled", [0.84, 0.86, 0.9]), mark = token("--chart-5", [0.7, 0.33, 0.04]);
    const v = [];
    box(v, 0, 0, n + 0.6, 2.5, -0.06, floor);
    for (let i = 0; i < n; i++) {
      box(v, x(i), 0.55, W, W, Math.max(0.02, subsidy[i] / subsidy[0] * H), front);
      box(v, x(i), -0.55, W, W, Math.max(0.02, total[i] / cap * H), back);
    }
    if (info) {
      const pos = info.height / interval;
      if (pos < n) box(v, x(0) - 0.5 + pos, 1.08, 0.05, 0.05, H * 1.06, mark);
    }
    mesh = ctx.buffer(new Float32Array(v), [["aPos", 3], ["aNor", 3], ["aCol", 3]]);
  }

  // labels: the value above each front bar, the era under it, and what the two rows are
  const tags = [];
  const tag = (text, cls, at) => {
    const el = document.createElement("span");
    el.className = "em-tag " + cls;
    el.textContent = text;
    labels.appendChild(el);
    tags.push({ el, at });
  };
  for (let i = 0; i < n; i++) {
    tag(fmtQbq(subsidy[i], unit), "em-tag-v", [x(i), Math.max(0.02, subsidy[i] / subsidy[0] * H) + 0.22, 0.55]);
    tag("era " + i, "em-tag-x", [x(i), -0.1, 1.25]);
  }
  tag("Block subsidy, QBQ", "em-tag-k", [x(n - 1) + 0.2, 0.9, 0.55]);
  tag("Issued by the end of the era", "em-tag-k", [x(0) - 0.2, H + 0.35, -0.55]);

  rebuild();
  gl.enable(gl.DEPTH_TEST);
  gl.clearColor(0, 0, 0, 0);
  canvas.hidden = false;
  let drawn = false;      // the static drawing stays until a frame has really been drawn

  let yaw = -0.42, held = false, lastX = 0, idleAt = 0;
  canvas.addEventListener("pointerdown", (e) => { held = true; lastX = e.clientX; canvas.setPointerCapture(e.pointerId); });
  canvas.addEventListener("pointermove", (e) => {
    if (!held) return;
    yaw = Math.max(-1.1, Math.min(1.1, yaw + (e.clientX - lastX) * 0.006));
    lastX = e.clientX; idleAt = performance.now() + 5000; run.kick();
  });
  const release = () => { held = false; };
  canvas.addEventListener("pointerup", release);
  canvas.addEventListener("pointercancel", release);

  const t0 = performance.now();
  run = loop(canvas, (now) => {
    fit(canvas, gl);
    const sway = run.moving && !held && now > idleAt ? Math.sin((now - t0) * 0.00035) * 0.12 : 0;
    // a long lens from far away: the bars stay close to upright
    const view = M.mul(M.translate(0, -1.0, -24), M.mul(M.rotX(0.36), M.rotY(yaw + sway)));
    const mvp = M.mul(M.perspective(0.3, canvas.width / canvas.height, 1, 80), view);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.uniformMatrix4fv(ctx.u("uMVP"), false, mvp);
    ctx.bind(mesh);
    gl.drawArrays(gl.TRIANGLES, 0, mesh.count);
    const w = canvas.clientWidth, h = canvas.clientHeight;
    for (const t of tags) {
      const p = M.project(mvp, t.at[0], t.at[1], t.at[2]);
      t.el.style.setProperty("transform", "translate(" + ((p[0] * 0.5 + 0.5) * w).toFixed(1) + "px," + ((0.5 - p[1] * 0.5) * h).toFixed(1) + "px) translate(-50%,-50%)");
    }
    if (!drawn) { drawn = true; fig.classList.add("is-3d"); }
  });
  new MutationObserver(() => { rebuild(); run.kick(); }).observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
}

/* Mounted when the figure comes near the screen: no WebGL context for a chart nobody has scrolled to. */
const figures = [...document.querySelectorAll("[data-emission]")];
if ("IntersectionObserver" in window) {
  const io = new IntersectionObserver((entries) => {
    entries.forEach((e) => { if (e.isIntersecting) { io.unobserve(e.target); mount(e.target); } });
  }, { rootMargin: "400px 0px" });
  figures.forEach((f) => io.observe(f));
} else figures.forEach(mount);
