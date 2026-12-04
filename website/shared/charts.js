/* Small SVG charts drawn with the design system's chart classes (design/assets/fx.css:
   .gk-chart, .gk-line, .gk-area, .gk-grid, .gk-axis). No dependencies, no inline styles
   (the pages run under style-src 'self'), every label escaped by the html tag. */
import { html, raw } from "./api.js";

const W = 640, H = 200, L = 8, R = 8, T = 14, B = 26;

/* points: [{ x, y }] with finite numbers, in x order. opts: { label, yFormat, xFormat, tone, marker: { x, label } } */
export function lineChart(points, opts = {}) {
  const pts = (points || []).filter((p) => p && Number.isFinite(p.x) && Number.isFinite(p.y));
  const label = opts.label || "Chart";
  if (pts.length < 2) {
    return html`<div class="gk-chart"><svg viewBox="0 0 ${W} ${H}" role="img" aria-label="${label}: not enough data"><text class="gk-empty" x="${W / 2}" y="${H / 2}" text-anchor="middle">Not enough data to draw</text></svg></div>`;
  }
  const xs = pts.map((p) => p.x), ys = pts.map((p) => p.y);
  const x0 = Math.min(...xs), x1 = Math.max(...xs);
  let y0 = Math.min(...ys), y1 = Math.max(...ys);
  if (opts.zero) y0 = Math.min(0, y0);
  if (y1 === y0) { y1 = y0 + 1; y0 = Math.max(0, y0 - 1); }
  const X = (x) => L + (x1 === x0 ? 0.5 : (x - x0) / (x1 - x0)) * (W - L - R);
  const Y = (y) => T + (1 - (y - y0) / (y1 - y0)) * (H - T - B);
  const path = pts.map((p, i) => (i ? "L" : "M") + X(p.x).toFixed(1) + "," + Y(p.y).toFixed(1)).join("");
  const area = path + "L" + X(x1).toFixed(1) + "," + (H - B) + "L" + X(x0).toFixed(1) + "," + (H - B) + "Z";
  const yf = opts.yFormat || ((v) => String(Math.round(v)));
  const xf = opts.xFormat || ((v) => String(Math.round(v)));
  const grid = [0, 0.5, 1].map((f) => {
    const y = T + f * (H - T - B);
    return html`<line class="gk-grid" x1="${L}" x2="${W - R}" y1="${y.toFixed(1)}" y2="${y.toFixed(1)}"/>`;
  });
  let marker = "";
  if (opts.marker && Number.isFinite(opts.marker.x) && opts.marker.x >= x0 && opts.marker.x <= x1) {
    const mx = X(opts.marker.x).toFixed(1);
    const anchor = opts.marker.x - x0 > (x1 - x0) * 0.7 ? "end" : "start";
    const lx = (Number(mx) + (anchor === "end" ? -6 : 6)).toFixed(1);
    // the label sits at mid height, clear of the axis labels in the corners
    marker = html`<line class="gk-cross" x1="${mx}" x2="${mx}" y1="${T}" y2="${H - B}"/><text class="gk-axis gk-target-label" x="${lx}" y="${(T + (H - T - B) / 2).toFixed(1)}" text-anchor="${anchor}">${opts.marker.label || ""}</text>`;
  }
  const tone = [1, 2, 3, 4, 5].includes(opts.tone) ? opts.tone : 1;
  return html`<div class="gk-chart" data-tone="${tone}"><svg viewBox="0 0 ${W} ${H}" role="img" aria-label="${label}">
    ${grid}
    <path class="gk-area" d="${raw(area)}"/><path class="gk-line" d="${raw(path)}"/>
    ${marker}
    <text class="gk-axis" x="${L}" y="${T + 10}">${yf(y1)}</text>
    <text class="gk-axis" x="${L}" y="${H - B - 4}">${yf(y0)}</text>
    <text class="gk-axis" x="${L}" y="${H - 6}">${xf(x0)}</text>
    <text class="gk-axis" x="${W - R}" y="${H - 6}" text-anchor="end">${xf(x1)}</text>
  </svg></div>`;
}
