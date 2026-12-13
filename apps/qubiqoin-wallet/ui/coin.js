/* The hero object of the wallet, the same Bloch sphere as in the hero of the websites.

   `emblem()` makes the still picture: the sphere at the moment its motion starts, drawn here as
   SVG from the same numbers as the website's still picture (website/bloch.py) and 3D scene
   (BLOCH in website/shared/coin3d.js; keep the three in step). It is always there and never
   moves. Every colour is a design token; the mark is the brand file itself
   (/assets/brand/qubiqoin-mark-on-light.svg), never redrawn.

   `placeCoin()` puts the one live sphere into the emblem that is on screen. The live sphere is
   the website's own WebGL module, unchanged (website/shared/coin3d.js on website/shared/gl.js,
   served here as /assets/coin3d.js and /assets/gl.js): it mounts on a `[data-coin]` slot that
   holds a canvas, and marks the slot `is-3d` once a frame has really been drawn; only then
   does app.css hide the still picture under it.

   The module is not even loaded, and no canvas exists, when effects are reduced in Settings
   (data-fx="low"), when the system asks for reduced motion, or in a narrow window. If WebGL
   is missing or a shader fails, the still picture simply stays. The sphere is decoration: it
   carries no information and sits beside the figures, never over them. */

const MARK = "/assets/brand/qubiqoin-mark-on-light.svg";
const WIDE = "(min-width: 760px)";            // the same limit as the module's own
const STILL = "(prefers-reduced-motion: reduce)";
const SIZES = { sm: 104, lg: 196 };           // app.css .emblem sizes; 148 px otherwise

let live = null;      // the slot the module draws into; made once, moved between emblems

function quiet() {
  return document.documentElement.getAttribute("data-fx") === "low" || window.matchMedia(STILL).matches;
}

/* ---- the still picture ---- */

// coin3d.js BLOCH (the emblems are too small for the |0> |1> labels, so the sphere uses radiusSmall)
const B = { elevation: 0.3, theta: 0.7, nutation: 0.12, nutationMs: 41000, phi0: 0.9, precessionMs: 26000, trail: 32, trailStepMs: 300,
  radius: 0.42, mark: 0.24, markMinPx: 16, clearUnits: 51.6, latticeEdge: 0.48 };
// strengths per theme, as in coin3d.js STRENGTH and site.css
const STRENGTH = {
  light: { body: 0.06, outline: 0.56, gridNear: 0.34, gridFar: 0.1, eqNear: 0.62, eqFar: 0.2, rim: 0.28, lattice: 0.24, spec: 0.9, lift: 0.3, trail: 0.95, plane: 0.04, axis: 0.32 },
  dark: { body: 0.14, outline: 0.5, gridNear: 0.38, gridFar: 0.1, eqNear: 0.7, eqFar: 0.24, rim: 0.62, lattice: 0.3, spec: 0.7, lift: 0.4, trail: 1, plane: 0.06, axis: 0.36 },
};
const NS = "http://www.w3.org/2000/svg";
const parts = new WeakMap();
let uid = 0;

const ce = Math.cos(B.elevation), se = Math.sin(B.elevation);
const view = (v) => [v[1], -se * v[0] + ce * v[2], ce * v[0] + se * v[2]];   // world (x to the reader, z to |0>) to view
function tipAt(t) {
  const th = B.theta + B.nutation * Math.sin(2 * Math.PI * t / B.nutationMs), ph = B.phi0 + 2 * Math.PI * t / B.precessionMs;
  return [Math.sin(th) * Math.cos(ph), Math.sin(th) * Math.sin(ph), Math.cos(th)];
}
const smooth = (a, b, x) => { const t = Math.max(0, Math.min(1, (x - a) / (b - a))); return t * t * (3 - 2 * t); };
const f2 = (v) => (Math.round(v * 100) / 100).toString();

function el(tag, attrs, style) {
  const e = document.createElementNS(NS, tag);
  for (const k in attrs) e.setAttribute(k, attrs[k]);
  for (const k in style || {}) e.style.setProperty(k, style[k]);      // CSSOM: allowed under style-src 'self'
  return e;
}

function picture(size) {
  const S = size, C = S / 2, R = B.radius * S, id = "bl" + (++uid) + "-";
  const XY = (p) => [C + p[0] * R, C - p[1] * R];
  const P = (p) => { const [x, y] = XY(p); return f2(x) + " " + f2(y); };
  const mk = Math.max(B.mark, B.markMinPx / R) / 56, clear = mk * B.clearUnits, fade = 0.1, edge = B.latticeEdge / B.radius;

  // a circle on the sphere (center + cos t e1 + sin t e2, view space) from a to b, split at the silhouette into near and far
  function circle(center, e1, e2, a, b) {
    const [ax, ay, bx, by] = [e1[0], e1[1], e2[0], e2[1]];
    const t0 = 0.5 * Math.atan2(2 * (ax * bx + ay * by), ax * ax + ay * ay - bx * bx - by * by);
    const u = [ax * Math.cos(t0) + bx * Math.sin(t0), ay * Math.cos(t0) + by * Math.sin(t0)];
    const v = [-ax * Math.sin(t0) + bx * Math.cos(t0), -ay * Math.sin(t0) + by * Math.cos(t0)];
    const shape = f2(Math.hypot(...u) * R) + " " + f2(Math.hypot(...v) * R) + " " + f2(Math.atan2(-u[1], u[0]) * 180 / Math.PI);
    const p = (t) => [0, 1, 2].map((i) => center[i] + Math.cos(t) * e1[i] + Math.sin(t) * e2[i]);
    const A = e1[2], Bz = e2[2], amp = Math.hypot(A, Bz), cuts = [a, b];
    if (amp > 1e-9 && Math.abs(center[2]) < amp) {
      const mid = Math.atan2(Bz, A), half = Math.acos(Math.max(-1, Math.min(1, -center[2] / amp)));
      for (const c of [mid - half, mid + half]) for (let k = -2; k <= 2; k++) if (c + 2 * Math.PI * k > a && c + 2 * Math.PI * k < b) cuts.push(c + 2 * Math.PI * k);
    }
    cuts.sort((x, y) => x - y);
    let near = "", far = "";
    for (let i = 0; i + 1 < cuts.length; i++) {
      const s = cuts[i], e = cuts[i + 1];
      if (e - s < 1e-6) continue;
      const n = Math.max(1, Math.ceil((e - s) / (Math.PI * 0.9)));
      let d = "M" + P(p(s));
      for (let j = 0; j < n; j++) {
        const s1 = s + (e - s) * j / n, e1_ = s + (e - s) * (j + 1) / n;
        const [x1, y1] = XY(p(s1)), [x2, y2] = XY(p((s1 + e1_) / 2)), [x3, y3] = XY(p(e1_));
        d += "A" + shape + " 0 " + ((x2 - x1) * (y3 - y2) - (y2 - y1) * (x3 - x2) > 0 ? 1 : 0) + " " + f2(x3) + " " + f2(y3);
      }
      if (p((s + e) / 2)[2] >= 0) near += d; else far += d;
    }
    return [near, far];
  }
  const step = Math.PI / 6, top = Math.acos(0.31);
  let gNear = "", gFar = "", eq = ["", ""];
  for (let k = -2; k <= 2; k++) {
    const c = Math.cos(k * step), s = Math.sin(k * step);
    const h = circle(view([0, 0, s]), view([c, 0, 0]), view([0, c, 0]), 0, 2 * Math.PI);
    if (k === 0) eq = h; else { gNear += h[0]; gFar += h[1]; }
  }
  for (let j = 0; j < 12; j++) {
    const lon = (j + 0.5) * step, h = circle([0, 0, 0], view([Math.cos(lon), Math.sin(lon), 0]), view([0, 0, 1]), -top, top);
    gNear += h[0]; gFar += h[1];
  }

  const w = tipAt(0), tip = view(w), foot = view([w[0], w[1], 0]), north = view([0, 0, 1]), south = view([0, 0, -1]);
  const [tx, ty] = XY(tip);
  const grad = (gid, tag, attrs, color, fn, count, power = 1) => {
    const g = el(tag, { id: id + gid, gradientUnits: "userSpaceOnUse", ...attrs });
    for (let i = 0; i <= count; i++) {
      const s = (i / count) ** power;
      g.appendChild(el("stop", { offset: f2(s), "stop-opacity": fn(s).toFixed(3) }, { "stop-color": color }));
    }
    return g;
  };
  const zz = (s) => Math.sqrt(Math.max(0, 1 - s * s));
  const cc = { cx: f2(C), cy: f2(C) };
  const side = (gid, dx, dy, reach, fn) => grad(gid, "linearGradient", { x1: f2(C - dx * reach * R), y1: f2(C + dy * reach * R), x2: f2(C + dx * reach * R), y2: f2(C - dy * reach * R) },
    "var(--brand-white)", (s) => fn(2 * s - 1), 20);

  const svg = el("svg", { viewBox: "0 0 " + S + " " + S, width: S, height: S, "aria-hidden": "true", focusable: "false" }, { display: "block", width: "100%", height: "100%", overflow: "visible" });
  const defs = el("defs", {});
  defs.append(
    grad("body", "radialGradient", { ...cc, r: f2(R) }, "var(--accent)", (s) => 0.23 + 0.77 * (1 - zz(s)) ** 2, 14, 0.5),
    grad("rim", "radialGradient", { ...cc, r: f2(R) }, "var(--accent)", (s) => (1 - zz(s)) ** 3, 14, 0.4),
    grad("lift", "radialGradient", { ...cc, r: f2(R) }, "var(--brand-blue-light)", (s) => (1 - zz(s)) ** 5, 14, 0.3),
    grad("fade", "radialGradient", { ...cc, r: f2(edge * R) }, "var(--brand-white)",
      (s) => (s * edge < 1 ? 0.5 * smooth(clear, clear + fade, s * edge) : smooth(edge, 1.06, s * edge) * smooth(1.15, 1.35, edge)), 40),
    grad("halo", "radialGradient", { cx: f2(tx), cy: f2(ty), r: "14" }, "var(--accent)", (s) => 0.22 * Math.exp(-((s * 14) ** 2) / 36), 8),
    grad("hole", "radialGradient", { ...cc, r: f2((clear + fade) * R) }, "var(--brand-black)", (s) => 1 - smooth(clear, clear + fade, s * (clear + fade)), 10),
    side("arc", -0.6227, 0.7825, 0.925, (t) => smooth(0.55, 0.97, t)),
    side("side", 0.6227, -0.7825, 1, (t) => smooth(0.2, 0.9, t)));
  const whole = { x: 0, y: 0, width: S, height: S };
  const mask = (mid, ...kids) => { const m = el("mask", { id: id + mid, maskUnits: "userSpaceOnUse", ...whole }); m.append(...kids); defs.appendChild(m); };
  mask("clear", el("rect", whole, { fill: "var(--brand-white)" }), el("circle", { ...cc, r: f2((clear + fade) * R), fill: "url(#" + id + "hole)" }));
  mask("fade-m", el("rect", { ...whole, fill: "url(#" + id + "fade)" }));
  mask("side-m", el("rect", { ...whole, fill: "url(#" + id + "side)" }));
  const blur = el("filter", { id: id + "soft", x: "-10%", y: "-10%", width: "120%", height: "120%" });
  blur.appendChild(el("feGaussianBlur", { stdDeviation: f2(0.03 * R * 0.42) }));
  defs.appendChild(blur);
  // the lattice: rows 0.135 R apart, each shifted by 2/5 of the 0.15 R step, so five rows repeat
  const b1 = 0.15 * R, ox = 0.06 * R, oy = 0.135 * R;
  const pat = el("pattern", { id: id + "dots", x: f2(C), y: f2(C), width: f2(b1), height: f2(5 * oy), patternUnits: "userSpaceOnUse" });
  for (let row = 0; row < 5; row++) {
    const x0 = ((-row * ox) % b1 + b1) % b1;
    for (const dx of x0 < 2 ? [0, b1] : [0]) for (const dy of row === 0 ? [0, 5 * oy] : [0]) pat.appendChild(el("circle", { cx: f2(x0 + dx), cy: f2(row * oy + dy), r: "1.1" }, { fill: "var(--accent)" }));
  }
  defs.appendChild(pat);
  svg.appendChild(defs);

  const line = (d, color, width, extra) => el("path", { d }, { fill: "none", stroke: color, "stroke-width": width, "vector-effect": "non-scaling-stroke", ...extra });
  const trail = [0, 1].map(() => el("g", {}, { fill: "none", stroke: "var(--accent)", "stroke-linecap": "round" }));
  for (let i = 0; i < B.trail - 1; i++) {
    const a = view(tipAt(-i * B.trailStepMs)), b = view(tipAt(-(i + 1) * B.trailStepMs)), age = (i + 0.5) / (B.trail - 1);
    trail[a[2] + b[2] >= 0 ? 0 : 1].appendChild(el("path", { d: "M" + P(a) + "L" + P(b), "stroke-width": f2(2.4 - 1.6 * age), "stroke-opacity": f2((1 - age) ** 1.3) }));
  }
  const group = (m, ...kids) => { const g = el("g", m ? { mask: "url(#" + id + m + ")" } : {}); g.append(...kids); return g; };
  const sphere = { ...cc, r: f2(R) };
  const p = {
    lattice: el("rect", { ...whole, fill: "url(#" + id + "dots)", mask: "url(#" + id + "fade-m)" }),
    body: el("circle", { ...sphere, fill: "url(#" + id + "body)" }),
    gridFar: line(gFar, "var(--accent)", "0.85"), eqFar: line(eq[1], "var(--accent)", "1.4"),
    trailFar: trail[1],
    plane: el("ellipse", { ...cc, rx: f2(R), ry: f2(R * se) }, { fill: "var(--accent)" }),
    axis: line("M" + P(south) + "L" + P(north), "var(--text-tertiary)", "0.8"),
    proj: line("M" + P(tip) + "L" + P(foot) + "M" + f2(C) + " " + f2(C) + "L" + P(foot), "var(--text-tertiary)", "0.9", { "stroke-dasharray": "3.3 2.7", opacity: "0.75" }),
    vec: line("M" + f2(C) + " " + f2(C) + "L" + P(tip), "var(--text-primary)", "1.7", { "stroke-linecap": "round" }),
    mark: el("image", { href: MARK, x: f2(C - 32 * mk * R), y: f2(C - 32 * mk * R), width: f2(64 * mk * R), height: f2(64 * mk * R) }),
    trail: trail[0],
    halo: el("circle", { cx: f2(tx), cy: f2(ty), r: "14", fill: "url(#" + id + "halo)" }),
    tip: el("circle", { cx: f2(tx), cy: f2(ty), r: "3.4" }, { fill: "var(--text-primary)" }),
    core: el("circle", { cx: f2(tx), cy: f2(ty), r: "1.3" }, { fill: "var(--brand-white)", opacity: "0.9" }),
    gridNear: line(gNear, "var(--accent)", "0.85"), eqNear: line(eq[0], "var(--accent)", "1.4"),
    rim: el("circle", { ...sphere, fill: "url(#" + id + "rim)" }),
    spec: el("circle", { ...cc, r: f2(0.925 * R), fill: "none", stroke: "url(#" + id + "arc)", "stroke-width": f2(0.036 * R), filter: "url(#" + id + "soft)" }),
    lift: el("circle", { ...sphere, fill: "url(#" + id + "lift)", mask: "url(#" + id + "side-m)" }),
    outline: el("circle", sphere, { fill: "none", stroke: "var(--accent)", "stroke-width": "1", "vector-effect": "non-scaling-stroke" }),
    poleN: el("circle", { cx: f2(XY(north)[0]), cy: f2(XY(north)[1]), r: "2" }, { fill: "var(--text-tertiary)", opacity: "0.9" }),
    poleS: el("circle", { cx: f2(XY(south)[0]), cy: f2(XY(south)[1]), r: "2" }, { fill: "var(--text-tertiary)", opacity: "0.5" }),
  };
  svg.append(p.lattice, p.body, group("clear", p.gridFar, p.eqFar), p.trailFar, p.plane, group("clear", p.axis, p.proj, p.vec), p.mark,
    p.trail, p.halo, p.tip, p.core, group("clear", p.gridNear, p.eqNear), p.rim, p.spec, p.lift, p.outline, p.poleN, p.poleS);
  parts.set(svg, p);
  paint(svg);
  return svg;
}

/* The strengths that differ between the themes; the colours follow the theme by themselves. */
function paint(svg) {
  const p = parts.get(svg);
  if (!p) return;
  const dark = !!svg.closest(".hero.card") || document.documentElement.getAttribute("data-theme") === "dark";
  p.mark.setAttribute("href", dark ? "/assets/brand/qubiqoin-mark-on-dark.svg" : MARK);
  const s = STRENGTH[dark ? "dark" : "light"];
  const set = (e, v) => e.style.setProperty("opacity", String(v));
  for (const k of ["lattice", "body", "gridFar", "eqFar", "plane", "axis", "gridNear", "eqNear", "rim", "spec", "lift", "outline"]) set(p[k], s[k]);
  set(p.trail, s.trail);
  set(p.trailFar, s.trail * 0.6);
}

export function emblem(size) {
  const box = document.createElement("div");
  box.className = "emblem" + (size ? " " + size : "");
  box.setAttribute("aria-hidden", "true");
  const still = document.createElement("div");
  still.className = "coin-static";          // app.css hides it under a slot in which the live sphere has drawn
  for (const [k, v] of [["inset", "0"], ["background", "none"], ["box-shadow", "none"], ["border-radius", "0"]]) still.style.setProperty(k, v);
  still.appendChild(picture(SIZES[size] || 148));
  box.appendChild(still);
  return box;
}

export function placeCoin() {
  // The balance card stays dark in both themes, including reduced-motion mode.
  for (const svg of document.querySelectorAll(".hero.card .coin-static svg:not([data-on-ink])")) {
    svg.setAttribute("data-on-ink", "");
    paint(svg);
  }
  if (quiet()) {
    // Out of the document, the module's loop stops by itself (its canvas is not on screen).
    if (live && live.isConnected) live.remove();
    return;
  }
  let home = null;
  for (const e of document.querySelectorAll(".emblem")) {
    if (e.offsetParent !== null) { home = e; break; }
  }
  if (!home) {
    if (live && live.isConnected) live.remove();
    return;
  }
  if (!live) {
    if (!window.matchMedia(WIDE).matches) return;
    live = document.createElement("div");
    live.className = "coin-live";
    live.setAttribute("data-coin", "");
    live.toggleAttribute("data-on-ink", !!home.closest(".hero.card"));
    const canvas = document.createElement("canvas");
    canvas.className = "coin-canvas";
    canvas.hidden = true;
    live.appendChild(canvas);
    home.appendChild(live);
    // The module mounts every [data-coin] slot it finds when it is evaluated: this one.
    import("/assets/coin3d.js").catch(() => { /* the still picture stays */ });
    return;
  }
  if (live.parentNode !== home) {
    live.toggleAttribute("data-on-ink", !!home.closest(".hero.card"));
    home.appendChild(live);
  }
}

// The system setting can change while the wallet is open.
try { window.matchMedia(STILL).addEventListener("change", placeCoin); } catch (e) { /* old engines: checked at the next render */ }
// The theme can change too: the still pictures take the strengths of the new one.
new MutationObserver(() => { for (const s of document.querySelectorAll(".coin-static svg")) paint(s); })
  .observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
