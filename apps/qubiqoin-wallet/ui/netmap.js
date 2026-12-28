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

import { MAP, project, landDots, mapBadges } from "/assets/worldmap.js";
import { colors, quiet } from "/ui/charts.js";

export const countryName = (() => {
  try { const n = new Intl.DisplayNames(["en"], { type: "region" }); return (c) => { try { return n.of(c) || c; } catch (e) { return c; } }; } catch (e) { return (c) => c; }
})();

const placed = k => k && Number.isFinite(k.lat) && Number.isFinite(k.lon);
const flag = code => /^[A-Z]{2}$/.test(code) ? String.fromCodePoint(...Array.from(code, c => c.charCodeAt(0) + 127397)) : code;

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
  const labels = document.createElement("div");
  labels.className = "nmap-labels";
  const marker = document.createElement("div");
  marker.className = "nmap-marker";
  marker.hidden = true;
  root.append(base, fx, labels, marker, tip);
  let zoom = false;
  if (!opts.compact) {
    const control = document.createElement("button");
    control.type = "button";
    control.className = "nmap-focus";
    control.textContent = "Focus network";
    control.addEventListener("click", () => {
      zoom = !zoom;
      control.textContent = zoom ? "Show world" : "Focus network";
      pulses = [];
      drawBase();
    });
    root.append(control);
  }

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
    if (zoom && pts.length >= 2) {
      const xs = pts.map((p) => p[0]), ys = pts.map((p) => p[1]);
      const x1 = Math.min(...xs), x2 = Math.max(...xs), y1 = Math.min(...ys), y2 = Math.max(...ys);
      const pad = Math.max(16, 0.065 * Math.max(x2 - x1, y2 - y1));
      sx = Math.max(150, x2 - x1 + 2 * pad); sy = Math.max(60, y2 - y1 + 2 * pad);
      cx = (x1 + x2) / 2; cy = (y1 + y2) / 2;
    }
    if (sx / sy < w / h) sx = (sy * w) / h; else sy = (sx * h) / w;
    if (!zoom) { sx *= 1.04; sy *= 1.04; }
    const x0 = sx >= MAP.width ? (MAP.width - sx) / 2 : Math.max(0, Math.min(MAP.width - sx, cx - sx / 2));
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
    nodes = counts.filter(placed).map((k) => ({ k, p: P(k.lon, k.lat), r: (3.2 + 4.6 * Math.sqrt(k.nodes / max)) * unit, hub: peer.some((x) => x.country === k.country) }));
    hubs = peer.map((x) => ({ k: x, p: P(x.lon, x.lat) }));
    lines = [];
    for (const n of nodes) for (const hb of hubs) {
      if (n.k.country === hb.k.country) continue;
      lines.push({ a: n.p, b: hb.p, c: curve(n.p, hb.p), w: n.k.nodes });
    }
    if (lines.length > 400) lines.length = 400;
  }

  /* Marks grow with the zoom, within limits: legible small, not clumsy large. */
  const scale = () => Math.max(0.72, Math.min(1.38, geo.k * 0.85));

  function drawBase() {
    if (!root.isConnected) return;
    layout();
    const C = colors(), g = size(base, geo.w, geo.h);
    const unit = scale();
    const { w, h } = geo;
    if (w < 2 || h < 2) return;
    const focus = hubs[0]?.p || [w / 2, h * .35];
    const glow = g.createRadialGradient(...focus, 0, ...focus, w * .63);
    glow.addColorStop(0, C.dark ? "#262329" : "#fff8f8");
    glow.addColorStop(1, C.dark ? "#101115" : "#eff1f5");
    g.fillStyle = glow; g.fillRect(0, 0, w, h);
    // The graticule follows the projection, even when focused on one region.
    g.strokeStyle = C.dark ? "#ffffff0c" : "#1416240c";
    g.lineWidth = 1; g.beginPath();
    for (let lon = -180; lon <= 180; lon += 30) {
      const x = Math.round(P(lon, 0)[0]) + .5;
      g.moveTo(x, 0); g.lineTo(x, h);
    }
    for (let lat = -30; lat <= 60; lat += 30) {
      const y = Math.round(P(0, lat)[1]) + .5;
      g.moveTo(0, y); g.lineTo(w, y);
    }
    g.stroke();
    const land = g.createLinearGradient(0, 0, 0, h);
    land.addColorStop(0, C.dark ? "#525665" : "#b2b6c1");
    land.addColorStop(.48, C.dark ? "#777985" : "#9196a4");
    land.addColorStop(1, C.dark ? "#474a55" : "#b8bcc6");
    g.fillStyle = land;
    const step = geo.k < .72 ? 3 : geo.k < 1.25 ? 2 : 1.5;
    const dot = Math.max(.64, Math.min(1.68, geo.k * step * .49));
    g.beginPath();
    for (const [mx, my] of landDots(step)) {
      const x = (mx - geo.x0) * geo.k, y = (my - geo.y0) * geo.k;
      if (x < -3 || y < -3 || x > w + 3 || y > h + 3) continue;
      g.moveTo(x + dot, y); g.arc(x, y, dot, 0, Math.PI * 2);
    }
    g.fill();
    g.lineCap = "round";
    const fade = 1 / Math.sqrt(Math.max(1, hubs.length));
    for (const l of lines) {
      const route = g.createLinearGradient(...l.a, ...l.b);
      route.addColorStop(0, C.dark ? "#ff7a84" : "#db3445");
      route.addColorStop(1, C.dark ? "#ff3049" : "#a90d23");
      g.strokeStyle = route;
      g.globalAlpha = Math.min(.84, .52 + Math.log2(1 + l.w) * .06) * fade;
      g.lineWidth = Math.min(1.7, .85 + Math.log2(1 + l.w) * .12) * unit;
      g.beginPath(); g.moveTo(...l.a); g.quadraticCurveTo(...l.c, ...l.b); g.stroke();
    }
    g.globalAlpha = 1;
    const control = root.querySelector(".nmap-focus");
    if (control) control.hidden = !zoom && nodes.length < 2;
    const points = nodes.map(n => ({x:n.p[0], y:n.p[1], radius:n.r + (n.hub ? 5 : 1), ...n.k}));
    if (control && !control.hidden) points.push({x:60, y:h + 14, radius:57});
    for (const hb of hubs) points.push({x:hb.p[0], y:hb.p[1], radius:10});
    const badges = mapBadges(points, w, h, opts.compact);
    const existing = new Map(Array.from(labels.children, el => [el.dataset.country, el]));
    for (const b of badges) {
      const k = b.point;
      g.strokeStyle = C.dark ? "#ebecf591" : "#28283295"; g.lineWidth = 1;
      g.beginPath(); g.moveTo(k.x, k.y); g.lineTo(b.endX, b.endY); g.stroke();
      let el = existing.get(k.country);
      existing.delete(k.country);
      if (!el) {
        el = document.createElement("button");
        el.type = "button";
        el.dataset.country = k.country;
        const icon = document.createElement("span");
        icon.className = "flag"; icon.textContent = flag(k.country);
        el.append(icon, document.createTextNode(k.country), document.createElement("b"));
        el.addEventListener("focus", () => describe(k.country, el));
        el.addEventListener("click", () => describe(k.country, el));
        el.addEventListener("blur", () => { tip.hidden = true; });
        labels.append(el);
      }
      el.className = "nmap-label" + (b.small ? " mini" : "");
      el.style.left = b.x + "px"; el.style.top = b.y + "px";
      el.style.width = b.w + "px"; el.style.height = b.h + "px";
      el.lastChild.textContent = String(k.nodes);
      el.setAttribute("aria-label", countryName(k.country) + ", " + k.nodes + " nodes");
    }
    for (const unused of existing.values()) unused.remove();
    marker.hidden = tip.hidden = true;
    for (const n of nodes) {
      g.fillStyle = "#ff203b35";
      g.beginPath(); g.arc(...n.p, n.r + 4 * unit, 0, Math.PI * 2); g.fill();
      g.beginPath(); g.arc(...n.p, n.r, 0, Math.PI * 2);
      g.fillStyle = "#f42742"; g.fill();
      g.lineWidth = 1.25; g.strokeStyle = C.dark ? "#ffdee2" : "#fff"; g.stroke();
    }
    for (const hb of hubs) {
      const n = nodes.find(x => x.k.country === hb.k.country);
      const r = (n ? n.r : 3) + 4 * unit;
      g.strokeStyle = C.dark ? "#ff6476" : "#b80020"; g.lineWidth = 1.5;
      g.beginPath(); g.arc(...hb.p, r, 0, Math.PI * 2); g.stroke();
      g.fillStyle = "#fff"; g.beginPath(); g.arc(...hb.p, 1.7 * unit, 0, Math.PI * 2); g.fill();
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

  function describe(country, anchor) {
    const n = nodes.find(x => x.k.country === country);
    if (!n) { marker.hidden = tip.hidden = true; return; }
    const peers = hubs.find(x => x.k.country === country)?.k.nodes;
    tip.textContent = countryName(country) + " · " + n.k.nodes + (n.k.nodes === 1 ? " node" : " nodes")
      + (peers ? " · " + peers + (peers === 1 ? " direct peer" : " direct peers") : "");
    tip.hidden = false;
    marker.hidden = false;
    marker.style.left = n.p[0] + "px";
    marker.style.top = n.p[1] + "px";
    const x = anchor ? anchor.offsetLeft + anchor.offsetWidth / 2 : n.p[0];
    const y = anchor ? anchor.offsetTop : n.p[1] - n.r;
    tip.style.left = Math.max(4, Math.min(geo.w - tip.offsetWidth - 4, x - tip.offsetWidth / 2)) + "px";
    tip.style.top = (y > tip.offsetHeight + 7 ? y - tip.offsetHeight - 6 : y + 30) + "px";
  }
  root.addEventListener("pointermove", e => {
    const badge = e.target.closest(".nmap-label");
    if (badge) { describe(badge.dataset.country, badge); return; }
    const r = root.getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top;
    let best = null, dist = 12;
    for (const n of nodes) {
      const d = Math.hypot(n.p[0] - x, n.p[1] - y) - n.r;
      if (d < dist) { dist = d; best = n; }
    }
    if (best) describe(best.k.country);
    else marker.hidden = tip.hidden = true;
  });
  root.addEventListener("keydown", e => { if (e.key === "Escape") describe(null); });
  root.addEventListener("pointerleave", () => describe(null));
  root.addEventListener("focusout", () => describe(null));
  new ResizeObserver(() => { key = ""; update(nm); }).observe(root);
  new MutationObserver(() => { key = ""; update(nm); }).observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });

  return { root, update, pulse, describe, hubs: () => hubs.map((x) => x.k.country) };
}

/* The counted countries as a list: name, count, a bar, and a mark on the peers' countries. */
export function countryList(h, nm, max, map) {
  const counts = nm && nm.geography === "country" ? nm.countries || [] : [];
  const peers = new Set(nm && nm.peers_reported ? (nm.peer_countries || []).map((k) => k.country) : []);
  const top = Math.max(1, ...counts.map((k) => k.nodes));
  return counts.slice(0, max || counts.length).map((k) => {
    const hub = peers.has(k.country);
    const name = countryName(k.country);
    const info = name + (hub ? " · Direct peer" : "") + (placed(k) ? "" : " · No centre known");
    const active = map && placed(k);
    const show = () => map.describe(k.country), clear = () => map.describe(null);
    return h("li", { class: "nm-row" + (hub ? " hub" : ""), title: info,
      on: active ? { pointerenter: show, pointerleave: clear } : undefined },
    h("span", { class: "nm-code flag", title: k.country, text: flag(k.country) }),
    active ? h("button", { type: "button", class: "nm-name", text: name, "aria-label": "Locate " + info,
      on: { focus: show, click: show, blur: clear, keydown: e => { if (e.key === "Escape") clear(); } } })
      : h("span", { class: "nm-name", text: info }),
    h("span", { class: "nm-bar" }, h("i", { data: { w: String(Math.round((k.nodes / top) * 100)) } })),
    h("b", { class: "nm-n", text: String(k.nodes) }));
  });
}

/* Bars get their width through the CSSOM (no style attribute: the page's policy forbids one). */
export function sizeBars(el) {
  for (const i of el.querySelectorAll(".nm-bar i[data-w]")) i.style.width = i.dataset.w + "%";
}
