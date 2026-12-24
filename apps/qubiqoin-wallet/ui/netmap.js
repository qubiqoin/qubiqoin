/* QUBIQOIN Wallet: the DNA Map in its "neural" form, on <canvas>.

   What is drawn, and only that:
     * a dot per DNA-observed country, sized by how many DNAs are counted there, at the centre
       of the country in whole degrees: counts, never a DNA (docs/spec/api.md, section 8);
     * rings around the countries of the DNA's own current connections (`peer_countries`), and
       a line from every other counted country to each of them: what this DNA knows of the
       nodes there reached it through those peers. A DNA that does not report its connections
       (older than 1.0.2) gets no lines, and the caption says so;
     * pulses along the lines when something real arrives: a block (the tip moved) or a
       transaction (a new id in the mempool). Nothing moves otherwise.

   The still picture is drawn when the data, the size or the theme change. Pulses run on a
   second canvas, only while one is under way, at most about 30 frames a second, never while
   the window is hidden; with effects reduced or less motion asked for, a pulse is one still
   highlight instead. */

import { MAP, project, landDots } from "/assets/worldmap.js";
import { colors, quiet } from "/ui/charts.js";

export const countryName = (() => {
  try { const n = new Intl.DisplayNames(["en"], { type: "region" }); return (c) => { try { return n.of(c) || c; } catch (e) { return c; } }; } catch (e) { return (c) => c; }
})();

const placed = (k) => k && k.lat !== null && k.lon !== null && k.lat !== undefined && k.lon !== undefined;

/* What a map's caption says about its lines, in one short line. */
export function linesCaption(nm, light) {
  if (!nm || nm.geography !== "country") return "";
  const who = light ? "the node you read from" : "your DNA";
  if (!nm.peers_reported) return "No lines: " + who + " does not report the countries of its connections (it is older than 1.0.2, or public).";
  const hubs = (nm.peer_countries || []).filter(placed);
  if (!hubs.length) return "No lines: none of the connections of " + who + " has a known country.";
  return "Lines: each country's DNAs reach " + who + " through its peers (ringed). Pulses: real blocks and transactions arriving.";
}

export function neuralMap(opts = {}) {
  const root = document.createElement("div");
  root.className = "nmap" + (opts.compact ? " compact" : "") + (opts.big ? " big" : "");
  const base = document.createElement("canvas");
  const fx = document.createElement("canvas");
  base.className = "nmap-base"; fx.className = "nmap-fx";
  base.setAttribute("role", "img");
  fx.setAttribute("aria-hidden", "true");
  const tip = document.createElement("div");
  tip.className = "nmap-tip"; tip.hidden = true;
  root.append(base, fx, tip);

  let nm = null, geo = { w: 0, h: 0, k: 1, x0: 0, y0: 0 }, nodes = [], hubs = [], lines = [], pulses = [], raf = 0, lastFx = 0, still = 0;
  let key = "";

  function size(c, w, h) {
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    if (c.width !== Math.round(w * dpr) || c.height !== Math.round(h * dpr)) { c.width = Math.round(w * dpr); c.height = Math.round(h * dpr); }
    const g = c.getContext("2d"); g.setTransform(dpr, 0, 0, dpr, 0, 0); g.clearRect(0, 0, w, h);
    return g;
  }
  const M = (lon, lat) => project(lon, Math.max(MAP.latBottom, Math.min(MAP.latTop, lat)));
  const P = (lon, lat) => { const [x, y] = M(lon, lat); return [(x - geo.x0) * geo.k, (y - geo.y0) * geo.k]; };
  /* The part of the world that holds the counted countries, with a margin, at the shape of the
     box: a network that lives in one region is drawn large enough to tell its countries apart.
     With fewer than two countries the whole world is shown. */
  function fit(w, h, places) {
    const pts = places.map((k) => M(k.lon, k.lat));
    let sx = MAP.width, sy = MAP.height, cx = MAP.width / 2, cy = MAP.height / 2;
    if (pts.length >= 2) {
      const xs = pts.map((p) => p[0]), ys = pts.map((p) => p[1]);
      const x1 = Math.min(...xs), x2 = Math.max(...xs), y1 = Math.min(...ys), y2 = Math.max(...ys);
      const pad = Math.max(16, 0.16 * Math.max(x2 - x1, y2 - y1));
      sx = Math.max(150, x2 - x1 + 2 * pad); sy = Math.max(60, y2 - y1 + 2 * pad);
      cx = (x1 + x2) / 2; cy = (y1 + y2) / 2;
    }
    if (sx / sy < w / h) sx = (sy * w) / h; else sy = (sx * h) / w;
    if (sx > MAP.width) { sx = MAP.width; sy = (sx * h) / w; }
    const x0 = sx >= MAP.width ? 0 : Math.max(0, Math.min(MAP.width - sx, cx - sx / 2));
    const y0 = sy >= MAP.height ? (MAP.height - sy) / 2 : Math.max(0, Math.min(MAP.height - sy, cy - sy / 2));
    return { w, h, k: w / sx, x0, y0 };
  }
  /* A curve from a to b that bows towards the pole, so lines that share a hub fan out. */
  function curve(a, b) {
    const mx = (a[0] + b[0]) / 2, my = (a[1] + b[1]) / 2, dx = b[0] - a[0], dy = b[1] - a[1];
    const len = Math.hypot(dx, dy) || 1, bow = Math.min(len * 0.22, geo.h * 0.35);
    let nx = -dy / len, ny = dx / len;
    if (ny > 0) { nx = -nx; ny = -ny; }
    return [mx + nx * bow, my + ny * bow];
  }
  const at = (l, t) => {
    const u = 1 - t;
    return [u * u * l.a[0] + 2 * u * t * l.c[0] + t * t * l.b[0], u * u * l.a[1] + 2 * u * t * l.c[1] + t * t * l.b[1]];
  };

  function layout() {
    const r = root.getBoundingClientRect();
    const w = Math.max(1, Math.round(r.width)), h = Math.max(1, Math.round(r.height));
    const counts = nm && nm.geography === "country" ? nm.countries || [] : [];
    const peer = nm && nm.peers_reported ? (nm.peer_countries || []).filter(placed) : [];
    geo = fit(w, h, counts.filter(placed).concat(peer));
    const max = Math.max(1, ...counts.map((k) => k.nodes));
    const unit = scale();
    nodes = counts.filter(placed).map((k) => ({ k, p: P(k.lon, k.lat), r: (2.6 + 7.5 * Math.sqrt(k.nodes / max)) * unit, hub: peer.some((x) => x.country === k.country) }));
    hubs = peer.map((x) => ({ k: x, p: P(x.lon, x.lat) }));
    lines = [];
    for (const n of nodes) for (const hb of hubs) {
      if (n.k.country === hb.k.country) continue;
      lines.push({ a: n.p, b: hb.p, c: curve(n.p, hb.p), w: n.k.nodes });
    }
    if (lines.length > 400) lines.length = 400;
  }

  /* Marks grow with the zoom, within limits: legible small, not clumsy large. */
  const scale = () => Math.max(0.6, Math.min(1.7, geo.k * 0.9));

  function drawBase() {
    if (!root.isConnected) return;
    layout();
    const C = colors(), g = size(base, geo.w, geo.h);
    const unit = scale();
    // A soft glow behind the centre of the network: the hub, else the middle.
    const focus = hubs[0] ? hubs[0].p : [geo.w / 2, geo.h / 2];
    const glow = g.createRadialGradient(focus[0], focus[1], 0, focus[0], focus[1], geo.w * 0.55);
    glow.addColorStop(0, C.dark ? "rgba(215,218,229,.06)" : "rgba(217,9,39,.05)"); glow.addColorStop(1, "rgba(0,0,0,0)");
    g.fillStyle = glow; g.fillRect(0, 0, geo.w, geo.h);
    g.fillStyle = C.text; g.globalAlpha = C.dark ? 0.42 : 0.36;
    const dot = Math.max(0.78, Math.min(2.4, geo.k * 0.78));
    for (const [mx, my] of landDots(3)) {
      const x = (mx - geo.x0) * geo.k, y = (my - geo.y0) * geo.k;
      if (x < -3 || y < -3 || x > geo.w + 3 || y > geo.h + 3) continue;
      g.beginPath(); g.arc(x, y, dot, 0, Math.PI * 2); g.fill();
    }
    g.globalAlpha = 1;
    // Lines, faint, thicker where more DNAs are counted.
    g.lineCap = "round";
    for (const l of lines) {
      g.strokeStyle = C.accent; g.globalAlpha = Math.min(0.55, 0.16 + Math.log2(1 + l.w) * 0.07) * (C.dark ? 1.2 : 1);
      g.lineWidth = Math.min(2.6, 0.7 + Math.log2(1 + l.w) * 0.35) * unit;
      g.beginPath(); g.moveTo(l.a[0], l.a[1]); g.quadraticCurveTo(l.c[0], l.c[1], l.b[0], l.b[1]); g.stroke();
    }
    g.globalAlpha = 1;
    // Counted countries.
    for (const n of nodes) {
      g.fillStyle = C.accent; g.globalAlpha = 0.16;
      g.beginPath(); g.arc(n.p[0], n.p[1], n.r + 4 * unit, 0, Math.PI * 2); g.fill();
      g.globalAlpha = 1;
      g.beginPath(); g.arc(n.p[0], n.p[1], n.r, 0, Math.PI * 2);
      const grad = g.createRadialGradient(n.p[0] - n.r * 0.35, n.p[1] - n.r * 0.35, 0, n.p[0], n.p[1], n.r);
      grad.addColorStop(0, C.dark ? "#ffbac3" : "#ad001a"); grad.addColorStop(1, C.accent);
      g.fillStyle = grad; g.fill();
      g.lineWidth = 1.2; g.strokeStyle = C.card; g.stroke();
      if (n.r >= 7 || opts.big) {
        g.fillStyle = C.dark ? "#111215" : "#ffffff"; g.font = "700 " + Math.max(8, Math.round(n.r * 0.95)) + "px " + C.font;
        g.textAlign = "center"; g.textBaseline = "middle"; g.fillText(String(n.k.nodes), n.p[0], n.p[1] + 0.5);
      }
    }
    // The countries of this DNA's own connections.
    for (const hb of hubs) {
      const n = nodes.find((x) => x.k.country === hb.k.country), r = (n ? n.r : 3) + 7 * unit;
      g.strokeStyle = C.accent; g.lineWidth = 1.6 * unit; g.globalAlpha = 0.9;
      g.beginPath(); g.arc(hb.p[0], hb.p[1], r, 0, Math.PI * 2); g.stroke();
      g.globalAlpha = 0.35; g.setLineDash([2 * unit, 3 * unit]);
      g.beginPath(); g.arc(hb.p[0], hb.p[1], r + 5 * unit, 0, Math.PI * 2); g.stroke(); g.setLineDash([]);
      g.globalAlpha = 1;
    }
    const counted = nodes.length;
    base.setAttribute("aria-label", counted
      ? "Map: DNAs counted in " + counted + (counted === 1 ? " country" : " countries") + ", each at the centre of its country" + (hubs.length ? "; lines to " + hubs.map((x) => countryName(x.k.country)).join(", ") + ", where this DNA's peers are" : "") + ". The same counts are listed next to the map."
      : "World map; no DNA with a known country yet.");
    drawFx(performance.now());
  }

  function drawFx(t) {
    const C = colors(), g = size(fx, geo.w, geo.h);
    const unit = scale();
    if (still && t < still) {
      // Less motion: one still highlight of the lines and the rings.
      g.strokeStyle = C.accent; g.globalAlpha = 0.55; g.lineWidth = 1.6 * unit;
      for (const l of lines) { g.beginPath(); g.moveTo(l.a[0], l.a[1]); g.quadraticCurveTo(l.c[0], l.c[1], l.b[0], l.b[1]); g.stroke(); }
      for (const hb of hubs) { g.beginPath(); g.arc(hb.p[0], hb.p[1], 16 * unit, 0, Math.PI * 2); g.stroke(); }
      g.globalAlpha = 1;
      return;
    }
    pulses = pulses.filter((p) => t < p.t0 + p.dur);
    for (const p of pulses) {
      const f = (t - p.t0) / p.dur;
      if (f < 0) continue;
      if (p.ring) {
        g.strokeStyle = C.accent; g.globalAlpha = (1 - f) * 0.8; g.lineWidth = (p.big ? 2.2 : 1.4) * unit;
        g.beginPath(); g.arc(p.ring[0], p.ring[1], (6 + f * (p.big ? 30 : 16)) * unit, 0, Math.PI * 2); g.stroke();
        continue;
      }
      const e = f < 0.5 ? 2 * f * f : 1 - Math.pow(-2 * f + 2, 2) / 2;
      // A short trail behind the head.
      for (let i = 4; i >= 0; i--) {
        const q = at(p.line, Math.max(0, e - i * 0.035));
        g.globalAlpha = (p.big ? 0.9 : 0.6) * (1 - i / 5) * (f > 0.85 ? (1 - f) / 0.15 : 1);
        g.fillStyle = i ? C.accent : (C.dark ? "#fff3f5" : "#ffffff");
        g.beginPath(); g.arc(q[0], q[1], ((p.big ? 2.6 : 1.7) - i * 0.25) * unit, 0, Math.PI * 2); g.fill();
      }
    }
    g.globalAlpha = 1;
  }

  function loop(t) {
    raf = 0;
    if (document.hidden || !root.isConnected) { pulses = []; size(fx, geo.w, geo.h); return; }
    if (t - lastFx >= 33) { lastFx = t; drawFx(t); }
    if (pulses.length) raf = requestAnimationFrame(loop);
  }

  /* A real event arrived: a block (`big`) or a transaction. */
  function pulse(ev) {
    if (document.hidden || !root.isConnected || !geo.w) return;
    const big = ev.kind === "block", t = performance.now();
    if (quiet()) {
      if (!lines.length && !hubs.length) return;
      still = t + 1200;
      drawFx(t);
      setTimeout(() => { still = 0; drawFx(performance.now()); }, 1250);
      return;
    }
    if (pulses.length > (big ? 240 : 80)) return;
    for (const hb of hubs) pulses.push({ ring: hb.p, t0: t + (big ? 900 : 500), dur: big ? 900 : 600, big });
    lines.forEach((l, i) => pulses.push({ line: l, t0: t + (i % 7) * 40, dur: (big ? 1100 : 800) + Math.hypot(l.b[0] - l.a[0], l.b[1] - l.a[1]) * 1.2, big }));
    if (!raf) raf = requestAnimationFrame(loop);
  }

  function update(netmap) {
    const k = JSON.stringify(netmap ? [netmap.geography, netmap.countries, netmap.peers_reported, netmap.peer_countries] : null);
    nm = netmap;
    if (k === key && geo.w) return;
    key = k;
    requestAnimationFrame(drawBase);
  }

  // Hover: the country under the pointer, named, with its count.
  let hoverRaf = 0, hx = 0, hy = 0;
  root.addEventListener("pointermove", (e) => {
    const r = root.getBoundingClientRect(); hx = e.clientX - r.left; hy = e.clientY - r.top;
    if (hoverRaf) return;
    hoverRaf = requestAnimationFrame(() => {
      hoverRaf = 0;
      let best = null, bd = 18;
      for (const n of nodes) { const d = Math.hypot(n.p[0] - hx, n.p[1] - hy) - n.r; if (d < bd) { bd = d; best = n; } }
      if (!best) { tip.hidden = true; return; }
      const peers = nm && nm.peer_countries ? nm.peer_countries.find((x) => x.country === best.k.country) : null;
      tip.textContent = countryName(best.k.country) + ": " + best.k.nodes + " DNA counted" + (peers ? "; " + peers.nodes + (peers.nodes === 1 ? " current connection" : " current connections") + " of the DNA here" : "") + ". The mark is the centre of the country, not a DNA.";
      tip.hidden = false;
      tip.style.left = Math.min(geo.w - 200, Math.max(0, best.p[0] + 12)) + "px";
      tip.style.top = Math.max(0, best.p[1] - 10) + "px";
    });
  });
  root.addEventListener("pointerleave", () => { tip.hidden = true; });
  new ResizeObserver(() => { key = ""; update(nm); }).observe(root);
  new MutationObserver(() => { key = ""; update(nm); }).observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });

  return { root, update, pulse, hubs: () => hubs.map((x) => x.k.country) };
}

/* The counted countries as a list: name, count, a bar, and a mark on the peers' countries. */
export function countryList(h, nm, max) {
  const counts = nm && nm.geography === "country" ? nm.countries || [] : [];
  const peers = new Set(nm && nm.peers_reported ? (nm.peer_countries || []).map((k) => k.country) : []);
  const top = Math.max(1, ...counts.map((k) => k.nodes));
  return counts.slice(0, max || counts.length).map((k) => h("li", { class: "nm-row" + (peers.has(k.country) ? " hub" : "") },
    h("span", { class: "nm-code flag", title: k.country, text: /^[A-Z]{2}$/.test(k.country) ? String.fromCodePoint(...Array.from(k.country, c => c.charCodeAt(0) + 127397)) : k.country }),
    h("span", { class: "nm-name", text: countryName(k.country) + (peers.has(k.country) ? " (your peer)" : "") + (placed(k) ? "" : " (not drawn: no centre known)") }),
    h("span", { class: "nm-bar" }, h("i", { data: { w: String(Math.round((k.nodes / top) * 100)) } })),
    h("b", { class: "nm-n", text: String(k.nodes) })));
}

/* Bars get their width through the CSSOM (no style attribute: the page's policy forbids one). */
export function sizeBars(el) {
  for (const i of el.querySelectorAll(".nm-bar i[data-w]")) i.style.width = i.dataset.w + "%";
}
