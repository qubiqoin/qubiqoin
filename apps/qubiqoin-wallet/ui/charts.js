/* QUBIQOIN Wallet: small charts on <canvas>, without any library.

   A chart is drawn when its data, its size or the theme changed, and at no other time: no
   animation loop runs. All charts share one scheduler that draws at most once per animation
   frame, waits while the window is hidden, and draws one chart at most every MIN_GAP ms, so a
   dashboard left open on a mining rig for days costs almost nothing. Colours are the design
   tokens (tokens.css), read again when the theme changes. Text is drawn as text on the canvas;
   nothing is parsed as markup. */

const MIN_GAP = 250;
const dirty = new Set();
let frame = 0;
let palette = null;

/* The design tokens a chart needs, resolved to colours the canvas understands. */
export function colors() {
  if (palette) return palette;
  const cs = getComputedStyle(document.documentElement);
  const v = (name, fallback) => (cs.getPropertyValue(name) || "").trim() || fallback;
  palette = {
    c1: v("--chart-1", "#2563eb"), c2: v("--chart-2", "#0891b2"), c3: v("--chart-3", "#1e3a8a"), c4: v("--chart-4", "#64748b"), c5: v("--chart-5", "#b45309"),
    grid: v("--chart-grid", "rgba(11,18,34,.1)"), fill: v("--chart-fill", "rgba(37,99,235,.16)"),
    text: v("--text-tertiary", "#5d687c"), strong: v("--text-primary", "#0b1222"), card: v("--bg-card", "#fff"),
    accent: v("--accent", "#2563eb"), ok: v("--status-success", "#047857"), warn: v("--status-warning", "#92400e"), bad: v("--status-error", "#b91c1c"),
    font: getComputedStyle(document.body).fontFamily || "system-ui, sans-serif",
    mono: v("--font-mono", "ui-monospace, monospace"),
    dark: document.documentElement.getAttribute("data-theme") === "dark",
  };
  return palette;
}

/* Effects reduced in Settings, or less motion asked for by the system. */
export function quiet() {
  return document.documentElement.getAttribute("data-fx") === "low" || matchMedia("(prefers-reduced-motion: reduce)").matches;
}

function flush() {
  frame = 0;
  if (document.hidden) return;
  const now = performance.now();
  for (const c of [...dirty]) {
    if (!c.canvas.isConnected) { dirty.delete(c); continue; }
    if (now - c.drawnAt < MIN_GAP) continue;
    dirty.delete(c);
    c.drawnAt = now;
    try { c.paint(); } catch (e) { console.error(e); }
  }
  if (dirty.size) setTimeout(() => { if (!frame) frame = requestAnimationFrame(flush); }, MIN_GAP);
}
export function schedule(c) {
  dirty.add(c);
  if (!frame && !document.hidden) frame = requestAnimationFrame(flush);
}
document.addEventListener("visibilitychange", () => { if (!document.hidden && dirty.size && !frame) frame = requestAnimationFrame(flush); });
/* A new theme or effects level: every chart is drawn again with the new colours. */
const all = new Set();
new MutationObserver(() => { palette = null; for (const c of all) schedule(c); }).observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "data-fx"] });

/* A canvas that follows the size of its box and the pixel ratio of the screen. */
export class Surface {
  constructor(cls, label) {
    this.canvas = document.createElement("canvas");
    this.canvas.className = "chart-canvas" + (cls ? " " + cls : "");
    this.canvas.setAttribute("role", "img");
    if (label) this.canvas.setAttribute("aria-label", label);
    this.drawnAt = 0;
    this.w = 0; this.h = 0;
    all.add(this);
    new ResizeObserver(() => schedule(this)).observe(this.canvas);
  }
  /* Resizes the backing store when needed and returns a context in CSS pixels. */
  ctx() {
    const r = this.canvas.getBoundingClientRect();
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const w = Math.max(1, Math.round(r.width)), h = Math.max(1, Math.round(r.height));
    if (this.canvas.width !== Math.round(w * dpr) || this.canvas.height !== Math.round(h * dpr)) {
      this.canvas.width = Math.round(w * dpr);
      this.canvas.height = Math.round(h * dpr);
    }
    this.w = w; this.h = h;
    const g = this.canvas.getContext("2d");
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    return g;
  }
  label(text) { this.canvas.setAttribute("aria-label", text); }
}

/* A monotone cubic through the points (Fritsch-Carlson): smooth, and never above or below
   the data between two points, so no peak is drawn that was not measured. */
function smooth(g, pts) {
  const n = pts.length;
  if (n < 3) { pts.forEach((p, i) => (i ? g.lineTo(p[0], p[1]) : g.moveTo(p[0], p[1]))); return; }
  const dx = [], dy = [], m = [], t = new Array(n);
  for (let i = 0; i < n - 1; i++) { dx.push(pts[i + 1][0] - pts[i][0]); dy.push(pts[i + 1][1] - pts[i][1]); m.push(dx[i] ? dy[i] / dx[i] : 0); }
  t[0] = m[0]; t[n - 1] = m[n - 2];
  for (let i = 1; i < n - 1; i++) t[i] = m[i - 1] * m[i] <= 0 ? 0 : (3 * (dx[i - 1] + dx[i])) / ((2 * dx[i] + dx[i - 1]) / m[i - 1] + (dx[i] + 2 * dx[i - 1]) / m[i]);
  g.moveTo(pts[0][0], pts[0][1]);
  for (let i = 0; i < n - 1; i++) {
    const h3 = dx[i] / 3;
    g.bezierCurveTo(pts[i][0] + h3, pts[i][1] + t[i] * h3, pts[i + 1][0] - h3, pts[i + 1][1] - t[i + 1] * h3, pts[i + 1][0], pts[i + 1][1]);
  }
}

/* Splits [[x, y|null]] at the nulls: a gap in the data is a gap in the line. */
function runs(points) {
  const out = []; let cur = [];
  for (const p of points) { if (p[1] === null || p[1] === undefined || !isFinite(p[1])) { if (cur.length) out.push(cur); cur = []; } else cur.push(p); }
  if (cur.length) out.push(cur);
  return out;
}

const clock = (t) => { const d = new Date(t); return String(d.getHours()).padStart(2, "0") + ":" + String(d.getMinutes()).padStart(2, "0"); };

/* A time series: one or two lines (the second on its own scale, at the right), an area under
   the first. `set()` takes the data; it is drawn when the scheduler next runs. */
export class LineChart extends Surface {
  constructor(o) {
    super("line-chart", o.label);
    this.o = Object.assign({ format: (v) => String(Math.round(v)), format2: null, empty: "No data yet", zero: true }, o);
    this.series = [];
    this.key = "";
  }
  set(series, note) {
    const key = JSON.stringify([series.map((s) => [s.points.length, s.points[0], s.points[s.points.length - 1]]), note]);
    if (key === this.key) return;
    this.key = key; this.series = series; this.note = note;
    schedule(this);
  }
  paint() {
    const g = this.ctx(), C = colors(), w = this.w, h = this.h;
    const pad = { l: 8, r: this.series.length > 1 ? 58 : 10, t: 12, b: 20 };
    const s0 = this.series[0];
    const has = s0 && s0.points.filter((p) => p[1] !== null).length >= 2;
    g.font = "12px " + C.font;
    if (!has) {
      g.fillStyle = C.text; g.textAlign = "center"; g.textBaseline = "middle";
      g.fillText(this.note || this.o.empty, w / 2, h / 2);
      return;
    }
    let t0 = Infinity, t1 = -Infinity;
    for (const s of this.series) for (const p of s.points) { if (p[0] < t0) t0 = p[0]; if (p[0] > t1) t1 = p[0]; }
    if (t1 <= t0) t1 = t0 + 1;
    const scale = (s, i) => {
      const vals = s.points.map((p) => p[1]).filter((v) => v !== null && isFinite(v));
      let lo = this.o.zero && i === 0 ? 0 : Math.min(...vals), hi = Math.max(...vals);
      if (hi <= lo) { hi = lo + (Math.abs(lo) || 1); }
      const span = hi - lo; hi += span * 0.12; if (!(this.o.zero && i === 0)) lo -= span * 0.08;
      // No axis below zero for figures that cannot be negative.
      if (Math.min(...vals) >= 0) lo = Math.max(0, lo);
      return { lo, hi };
    };
    const scales = this.series.map(scale);
    const left = pad.l + 54;
    const X = (t) => left + ((t - t0) / (t1 - t0)) * (w - left - pad.r);
    const Y = (v, k) => pad.t + (1 - (v - scales[k].lo) / (scales[k].hi - scales[k].lo)) * (h - pad.t - pad.b);
    // Grid and labels of the first scale on the left, of the second on the right.
    g.strokeStyle = C.grid; g.lineWidth = 1; g.fillStyle = C.text; g.textBaseline = "middle";
    for (let i = 0; i <= 3; i++) {
      const y = Math.round(pad.t + (i / 3) * (h - pad.t - pad.b)) + 0.5;
      g.beginPath(); g.moveTo(left, y); g.lineTo(w - pad.r, y); g.stroke();
      const v0 = scales[0].hi - (i / 3) * (scales[0].hi - scales[0].lo);
      g.textAlign = "right"; g.fillText(this.o.format(v0), left - 6, y);
      if (scales[1]) { const v1 = scales[1].hi - (i / 3) * (scales[1].hi - scales[1].lo); g.textAlign = "left"; g.fillText((this.o.format2 || this.o.format)(v1), w - pad.r + 6, y); }
    }
    g.textBaseline = "alphabetic"; g.textAlign = "left";
    g.fillText(clock(t0), left, h - 5);
    g.textAlign = "right"; g.fillText(clock(t1), w - pad.r, h - 5);
    this.series.forEach((s, k) => {
      const col = C[s.color || (k ? "c2" : "c1")] || s.color;
      for (const run of runs(s.points)) {
        const pts = run.map((p) => [X(p[0]), Y(p[1], k)]);
        if (k === 0 && this.o.area !== false && pts.length > 1) {
          const grad = g.createLinearGradient(0, pad.t, 0, h - pad.b);
          grad.addColorStop(0, C.fill); grad.addColorStop(1, "rgba(0,0,0,0)");
          g.beginPath(); smooth(g, pts); g.lineTo(pts[pts.length - 1][0], h - pad.b); g.lineTo(pts[0][0], h - pad.b); g.closePath();
          g.fillStyle = grad; g.fill();
        }
        g.beginPath(); smooth(g, pts);
        g.strokeStyle = col; g.lineWidth = k ? 1.5 : 2; g.setLineDash(k ? [4, 3] : []); g.lineJoin = "round"; g.lineCap = "round";
        g.stroke(); g.setLineDash([]);
        if (pts.length === 1) { g.fillStyle = col; g.beginPath(); g.arc(pts[0][0], pts[0][1], 2.5, 0, Math.PI * 2); g.fill(); }
      }
      // The last value, marked.
      const last = [...s.points].reverse().find((p) => p[1] !== null && isFinite(p[1]));
      if (last && k === 0) { g.fillStyle = col; g.beginPath(); g.arc(X(last[0]), Y(last[1], k), 3.5, 0, Math.PI * 2); g.fill(); }
    });
  }
}

/* Bars, one per block: the time since the block before. Blocks that pay this wallet's mining
   address are drawn in the accent colour, the target spacing as a dashed line. */
export class BarChart extends Surface {
  constructor(o) {
    super("bar-chart", o.label);
    this.o = Object.assign({ empty: "No blocks yet", target: null }, o);
    this.bars = []; this.key = "";
  }
  set(bars, note) {
    const key = JSON.stringify([bars, note]);
    if (key === this.key) return;
    this.key = key; this.bars = bars; this.note = note;
    schedule(this);
  }
  paint() {
    const g = this.ctx(), C = colors(), w = this.w, h = this.h;
    g.font = "12px " + C.font;
    const bars = this.bars.filter((b) => b.value !== null && isFinite(b.value));
    if (bars.length < 1) {
      g.fillStyle = C.text; g.textAlign = "center"; g.textBaseline = "middle";
      g.fillText(this.note || this.o.empty, w / 2, h / 2);
      return;
    }
    const pad = { l: 44, r: 8, t: 10, b: 18 };
    const vals = bars.map((b) => Math.max(0, b.value));
    const hi = Math.max(this.o.target || 0, ...vals) * 1.15 || 1;
    const Y = (v) => pad.t + (1 - v / hi) * (h - pad.t - pad.b);
    g.strokeStyle = C.grid; g.lineWidth = 1; g.fillStyle = C.text; g.textBaseline = "middle"; g.textAlign = "right";
    for (let i = 0; i <= 2; i++) {
      const v = (hi * (2 - i)) / 2, y = Math.round(Y(v)) + 0.5;
      g.beginPath(); g.moveTo(pad.l, y); g.lineTo(w - pad.r, y); g.stroke();
      g.fillText(Math.round(v) + " s", pad.l - 6, y);
    }
    const n = this.bars.length, slot = (w - pad.l - pad.r) / n, bw = Math.max(1.5, Math.min(14, slot * 0.68));
    this.bars.forEach((b, i) => {
      if (b.value === null || !isFinite(b.value)) return;
      const x = pad.l + slot * i + (slot - bw) / 2, y = Y(Math.max(0, b.value));
      g.fillStyle = b.mine ? C.accent : C.c4;
      g.globalAlpha = b.mine ? 1 : 0.55;
      g.beginPath();
      if (g.roundRect) g.roundRect(x, y, bw, h - pad.b - y, [Math.min(3, bw / 2), Math.min(3, bw / 2), 0, 0]); else g.rect(x, y, bw, h - pad.b - y);
      g.fill();
      g.globalAlpha = 1;
    });
    if (this.o.target) {
      const y = Math.round(Y(this.o.target)) + 0.5;
      g.strokeStyle = C.c5; g.setLineDash([5, 4]); g.beginPath(); g.moveTo(pad.l, y); g.lineTo(w - pad.r, y); g.stroke(); g.setLineDash([]);
      g.fillStyle = C.c5; g.textAlign = "left"; g.textBaseline = "bottom"; g.fillText("target " + this.o.target + " s", pad.l + 4, y - 2);
    }
    g.fillStyle = C.text; g.textBaseline = "alphabetic"; g.textAlign = "left";
    if (this.bars[0] && this.bars[0].label) g.fillText(this.bars[0].label, pad.l, h - 4);
    g.textAlign = "right";
    if (this.bars[n - 1] && this.bars[n - 1].label) g.fillText(this.bars[n - 1].label, w - pad.r, h - 4);
  }
}

/* A ring gauge for one reading (temperature, power, fan, load): drawn once per new value. */
export class Gauge extends Surface {
  constructor(o) {
    super("gauge", o.label);
    this.o = o; this.key = "";
  }
  set(value, max, text, tone) {
    const key = JSON.stringify([value, max, text, tone]);
    if (key === this.key) return;
    this.key = key; this.value = value; this.max = max; this.text = text; this.tone = tone;
    schedule(this);
  }
  paint() {
    const g = this.ctx(), C = colors(), w = this.w, h = this.h;
    const r = Math.max(10, Math.min(w, h) / 2 - 6), cx = w / 2, cy = h / 2;
    const a0 = Math.PI * 0.75, a1 = Math.PI * 2.25;
    g.lineCap = "round"; g.lineWidth = Math.max(5, r * 0.16);
    g.strokeStyle = C.grid; g.beginPath(); g.arc(cx, cy, r, a0, a1); g.stroke();
    const has = this.value !== null && this.value !== undefined && isFinite(this.value) && this.max > 0;
    if (has) {
      const f = Math.max(0, Math.min(1, this.value / this.max));
      g.strokeStyle = C[this.tone] || C.accent;
      g.beginPath(); g.arc(cx, cy, r, a0, a0 + (a1 - a0) * f); g.stroke();
    }
    g.fillStyle = has ? C.strong : C.text; g.textAlign = "center"; g.textBaseline = "middle";
    g.font = "600 " + Math.round(r * 0.42) + "px " + C.font;
    g.fillText(has ? this.text : "-", cx, cy);
    g.font = Math.max(10, Math.round(r * 0.2)) + "px " + C.font; g.fillStyle = C.text;
    g.fillText(this.o.name, cx, cy + r * 0.62);
  }
}
