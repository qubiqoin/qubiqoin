/* /network/: the health dashboard (/v1/health) and the DNA Map (/v1/netmap) in three forms
   of the same data: a flat map (2D), a globe (3D) and a table.

   No IP address appears anywhere: the API does not send one, and this page shows only the
   keyed id, kind, capabilities, version, state and hour it does send. The reference DNA
   software publishes no country and no position (it holds no geolocation data, and looking an
   address up would disclose it), so with it every DNA is "without a known location": the flat
   map says so instead of staying silently empty, the globe draws them on its outer ring and
   the table lists them. An observer that brings its own data may send a country and a rounded
   position; those are drawn. One observer does not see the whole network, and the page says so.

   The globe is an alternative, never a requirement: it is offered only when WebGL works and
   effects are on. Otherwise its button is disabled with the reason, and the 2D map shows. */
import { get, resume, listOf, whyUnavailable, html, raw, setHTML, fmtInt, utcHour, num } from "./api.js";
import { healthBody } from "./explorer.js";
import { MAP, project, landDots } from "./worldmap.js";
import { create as createGlobe } from "./netmap3d.js";

const healthEl = document.getElementById("health");
const mapEl = document.getElementById("dnaMap");
const tableEl = document.getElementById("dnaTable");
const noteEl = document.getElementById("dnaNote");
const globeNote = document.getElementById("dnaGlobeNote");

const KIND = { full: "Full DNA", light: "Light DNA", archive: "Archive DNA", pruned: "Pruned DNA", seed: "Seed DNA", relay: "Relay DNA", unknown: "Unknown" };
const STATE = { connected: ["Connected", "ok"], stale: ["Stale", "warn"], offline: ["Offline", ""] };
/* Kind and state are compared in lower case, and the keyed id may be called `id` or `node`:
   the API contract and the networking crate's own view differ in exactly that. */
const low = (v) => (typeof v === "string" ? v.toLowerCase() : "");

function unavailable(what, deep) {
  const text = whyUnavailable() === "no_answer"
    ? "The DNA that serves this site did not answer, so " + what + " cannot be shown. Nothing is shown rather than old or invented data."
    : "Pre-launch: the QUBIQOIN Network has not launched, so there is no " + what + " to show yet.";
  // the heading level follows the section the box sits in
  return deep
    ? html`<div class="state-box" role="status"><h4 class="t-h3">Network data unavailable</h4><p>${text}</p></div>`
    : html`<div class="state-box" role="status"><h3 class="t-h3">Network data unavailable</h3><p>${text}</p></div>`;
}
const loading = html`<div class="state-box" role="status" aria-busy="true"><span class="skel state-skel">Loading</span><span class="skel state-skel short">Loading</span></div>`;

/* DNA at the same rounded position become one mark with a count. Those without a usable
   position are counted apart: they are never placed on a guessed spot. */
function groupNodes(nodes) {
  const groups = new Map();
  let nowhere = { n: 0, connected: 0, stale: 0 };
  nodes.forEach((n) => {
    const lat = num(n.lat), lon = num(n.lon), st = low(n.state);
    const placed = n.lat !== null && n.lon !== null && n.lat !== undefined && n.lon !== undefined &&
      lat !== null && lon !== null && lat >= -90 && lat <= 90 && lon >= -180 && lon <= 180;
    const g = placed ? (groups.get(lat.toFixed(1) + "," + lon.toFixed(1)) || { lat, lon, n: 0, connected: 0, stale: 0 }) : nowhere;
    g.n += 1;
    if (st === "connected") g.connected += 1;
    else if (st === "stale") g.stale += 1;
    if (placed) groups.set(lat.toFixed(1) + "," + lon.toFixed(1), g);
  });
  return { placed: [...groups.values()], nowhere };
}
const stateOf = (g) => (g.connected ? "on" : g.stale ? "stale" : "off");

function world(grouped) {
  const land = landDots().map(([x, y]) => `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="1.5"/>`).join("");
  const marks = grouped.placed.map((g) => {
    const [x, y] = project(g.lon, Math.max(MAP.latBottom, Math.min(MAP.latTop, g.lat)));
    const r = Math.min(11, 4 + Math.sqrt(g.n) * 1.6);
    return html`<g class="map-node ${g.connected ? "on" : "off"}"><circle class="map-halo" cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${(r + 4).toFixed(1)}"/><circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${r.toFixed(1)}"/>
      ${g.n > 1 ? html`<text x="${x.toFixed(1)}" y="${(y + 3.2).toFixed(1)}" text-anchor="middle">${g.n}</text>` : ""}
      <title>${g.n} DNA near ${g.lat.toFixed(0)}\u00b0, ${g.lon.toFixed(0)}\u00b0 (${g.connected} connected)</title></g>`;
  });
  return html`<svg class="map-svg" viewBox="0 0 ${MAP.width} ${MAP.height}" role="img" aria-label="World map with ${grouped.placed.length} positions of observed DNA. The same data is in the table.">
    <g class="map-land">${raw(land)}</g>${marks}</svg>`;
}

const hasPlace = (n) => n.lat !== null && n.lon !== null && n.lat !== undefined && n.lon !== undefined && num(n.lat) !== null && num(n.lon) !== null;
const countryOf = (n) => (typeof n.country === "string" && /^[A-Za-z]{2}$/.test(n.country) ? n.country.toUpperCase() : null);

function table(nodes) {
  if (!nodes.length) return html`<p class="ex-empty">This observer has not seen any DNA yet.</p>`;
  // country and position are columns only when this observer publishes them for at least one DNA
  const geo = nodes.some((n) => hasPlace(n) || countryOf(n));
  const rows = nodes.slice(0, 500).map((n) => {
    const st = STATE[low(n.state)] || [String(n.state ?? "Unknown").slice(0, 20), ""];
    const caps = Array.isArray(n.capabilities) ? n.capabilities.filter((c) => typeof c === "string").join(", ").slice(0, 60) : "";
    return html`<tr><td data-label="DNA id" class="mono">${String(n.id ?? n.node ?? "").slice(0, 32)}</td><td data-label="Kind">${KIND[low(n.kind)] || String(n.kind ?? "Unknown").slice(0, 20)}</td>
      <td data-label="Capabilities">${caps || "\u2014"}</td>
      <td data-label="Version"><span class="ua">${String(n.version ?? "not reported").slice(0, 40)}</span></td>
      ${geo ? html`<td data-label="Country">${countryOf(n) || "not known"}</td><td data-label="Position">${hasPlace(n) ? "shown, rounded" : "not known"}</td>` : ""}
      <td data-label="State"><span class="pill ${st[1]}">${st[0]}</span></td><td data-label="Last seen, to the hour">${utcHour(n.last_seen)}</td></tr>`;
  });
  return html`<div class="table-wrap"><table class="data"><caption class="sr-only">Observed DNA: id, kind, capabilities, software version${geo ? ", country, position" : ""}, state and the hour it was last seen. No IP addresses.</caption>
    <thead><tr><th scope="col">DNA id</th><th scope="col">Kind</th><th scope="col">Capabilities</th><th scope="col">Version</th>${geo ? html`<th scope="col">Country</th><th scope="col">Position</th>` : ""}<th scope="col">State</th><th scope="col">Last seen, to the hour</th></tr></thead>
    <tbody>${rows}</tbody></table></div>${nodes.length > 500 ? html`<p class="t-caption">Showing the first 500 of ${fmtInt(nodes.length)}.</p>` : ""}
    ${geo ? "" : html`<p class="t-caption">This observer publishes no country and no position for any DNA, so the table has no such columns.</p>`}`;
}

/* ---- the 2D / 3D / Table switch ---- */
const box = document.querySelector("[data-map-views]");
const buttons = box ? [...box.querySelectorAll("[data-map-view]")] : [];
const panels = box ? [...box.querySelectorAll("[data-map-panel]")] : [];
let globe = null, globeTried = false, lastGrouped = null, view = "2d";

function globeMarks(grouped) {
  const marks = grouped.placed.map((g) => ({ lat: g.lat, lon: g.lon, n: g.n, state: stateOf(g) }));
  if (grouped.nowhere.n) {
    // one mark for every 1 to 8 DNA without a position, so the ring shows that they exist without pretending a place
    const count = Math.min(24, grouped.nowhere.n);
    for (let i = 0; i < count; i++) marks.push({ lat: null, lon: null, n: Math.ceil(grouped.nowhere.n / count), state: i < Math.round(count * grouped.nowhere.connected / grouped.nowhere.n) ? "on" : "off" });
  }
  return marks;
}

function ensureGlobe() {
  if (globeTried) return globe;
  globeTried = true;
  const canvas = document.getElementById("dnaGlobe");
  globe = canvas ? createGlobe(canvas) : null;
  if (globe && lastGrouped) globe.setNodes(globeMarks(lastGrouped));
  return globe;
}

function show(next) {
  if (next === "3d" && !ensureGlobe()) next = "2d";
  view = next;
  buttons.forEach((b) => b.setAttribute("aria-pressed", b.getAttribute("data-map-view") === view ? "true" : "false"));
  panels.forEach((p) => { p.hidden = p.getAttribute("data-map-panel") !== view; });
  if (view === "3d" && globe) globe.kick();
}

if (box) {
  box.classList.add("is-switched");
  const b3 = buttons.find((b) => b.getAttribute("data-map-view") === "3d");
  buttons.forEach((b) => b.addEventListener("click", () => show(b.getAttribute("data-map-view"))));
  // the globe is the first view only where it can run; it is created when first shown
  const can = !!ensureGlobe();
  if (!can && b3) {
    b3.disabled = true;
    b3.title = "The 3D view needs WebGL and is off when effects are reduced. The 2D map and the table show the same data.";
  }
  show(can ? "3d" : "2d");
}

let down = false;

async function load(first) {
  if (first) { setHTML(healthEl, loading); setHTML(tableEl, loading); }
  const [h, m] = await Promise.all([get("/v1/health", { maxAge: 20000 }), get("/v1/netmap", { maxAge: 20000 })]);
  down = h.state !== "ok" || m.state !== "ok";
  setHTML(healthEl, h.state === "ok" ? healthBody(h.data) : unavailable("network health"));
  if (m.state === "ok") {
    const nodes = listOf(m.data, "nodes").items;
    const on = nodes.filter((n) => low(n.state) === "connected").length;
    lastGrouped = groupNodes(nodes);
    const placed = lastGrouped.placed.length, nowhere = lastGrouped.nowhere.n;
    // nothing can be placed: say so in the map itself, never leave an unexplained empty picture
    setHTML(mapEl, html`${nodes.length && !placed ? html`<p class="map-empty" role="status" data-map-empty><b>No DNA can be placed on the map.</b> This observer knows ${fmtInt(nowhere)} DNA and a position for none:
      the DNA software publishes no location. Every DNA is listed in the table and drawn on the outer ring of the globe.</p>` : ""}${world(lastGrouped)}`);
    setHTML(tableEl, table(nodes));
    if (globe) globe.setNodes(globeMarks(lastGrouped));
    const obs = m.data.observer;
    const text = typeof obs === "string" ? obs : obs && typeof obs.note === "string" ? obs.note : "";
    const total = Number.isSafeInteger(m.data.nodes_total) && m.data.nodes_total > nodes.length ? m.data.nodes_total : nodes.length;
    const where = nowhere ? html` ${nowhere === nodes.length ? (nowhere === 1 ? "Its location is not known" : "None has a known location") : fmtInt(nowhere) + (nowhere === 1 ? " has" : " have") + " no known location"}: the flat map leaves ${nowhere === 1 ? "it" : "them"} out, and the globe draws ${nowhere === 1 ? "it" : "them"} on its outer ring.` : "";
    setHTML(noteEl, html`<b>${fmtInt(total)} DNA observed, ${fmtInt(on)} connected.</b>${where} ${text ? html`Observer's note: ${text.slice(0, 300)}` : ""}`);
    if (globeNote) globeNote.textContent = "Drag, or use the arrow keys, to turn the globe.";
  } else {
    const gone = whyUnavailable() === "no_answer";
    lastGrouped = groupNodes([]);
    setHTML(mapEl, world(lastGrouped));
    setHTML(tableEl, unavailable("DNA Map", true));
    if (globe) globe.setNodes([]);
    setHTML(noteEl, html`No DNA is drawn: ${gone ? "the observer did not answer." : "the network has not launched."}`);
    if (globeNote) globeNote.textContent = (gone ? "The observer did not answer, so the globe is empty." : "The network has not launched, so the globe is empty.") + " Drag, or use the arrow keys, to turn it.";
  }
}

if (healthEl && mapEl) {
  load(true);
  setInterval(() => { if (!document.hidden) load(false); }, 60000);
  // when the header's status check sees the DNA again, or loses it, this page follows at once
  window.addEventListener("qbq-info", (e) => { if (!!e.detail === down) { resume(); load(false); } });
}
