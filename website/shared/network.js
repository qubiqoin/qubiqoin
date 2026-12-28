/* /network/: the health dashboard (/v1/health) and the DNA Map (/v1/netmap) in three forms
   of the same data: a flat map (2D), a globe (3D) and a table.

   No IP address appears anywhere: the API does not send one. Geography is never per DNA: the
   `country`, `lat` and `lon` of every node entry are null (docs/spec/api.md, section 8). Only an
   observer started with a country table (`geography: "country"`) sends `countries`: how many of
   the DNA it observes are in each country, with the centre of that country in whole degrees.
   The flat map and the globe draw those counts at the centres, labelled as counts at a centre,
   and show the credit the data source asks for. Without a table (`geography: "none"`, the
   default) nothing is placed: the flat map says so instead of staying silently empty, the globe
   draws the DNA on its outer ring and the table lists them. One observer does not see the
   whole network, and the page says so.

   The globe is an alternative, never a requirement: it is offered only when WebGL works and
   effects are on. Otherwise its button is disabled with the reason, and the 2D map shows.

   The flat map is the live map of pulsemap.js, as on the landing pages: a line from each
   country to the seed DNA that serves this page, and a pulse when the heartbeat of site.js sees
   a new block or new transactions waiting at the seed. */
import { config, get, resume, listOf, whyUnavailable, html, raw, setHTML, fmtInt, utcHour } from "./api.js";
import { healthBody } from "./explorer.js";
import { MAP, project, landDots } from "./worldmap.js";
import { create as createGlobe } from "./netmap3d.js";
import { fx, supported } from "./gl.js";
import { countryCounts, countryFlag, mapModel, mountPulseMap } from "./pulsemap.js";
import { lastTip } from "./site.js";

export { countryCounts };

const healthEl = document.getElementById("health");
const mapEl = document.getElementById("dnaMap");
const tableEl = document.getElementById("dnaTable");
const noteEl = document.getElementById("dnaNote");
const globeNote = document.getElementById("dnaGlobeNote");
const creditEl = document.getElementById("dnaGeoCredit");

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

export function world(grouped) {
  const land = landDots().map(([x, y]) => `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="1.5"/>`).join("");
  const marks = grouped.placed.map((g) => {
    const [x, y] = project(g.lon, Math.max(MAP.latBottom, Math.min(MAP.latTop, g.lat)));
    const r = Math.min(12, 5 + Math.sqrt(g.n) * 1.6);
    return html`<g class="map-node on"><circle class="map-halo" cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${(r + 4).toFixed(1)}"/><circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${r.toFixed(1)}"/>
      <text x="${x.toFixed(1)}" y="${(y + 3.2).toFixed(1)}" text-anchor="middle">${g.n}</text>
      <title>${g.n} DNA counted in ${g.country}. The mark is at the centre of the country, not at any DNA.</title></g>`;
  });
  return html`<svg class="map-svg" viewBox="0 0 ${MAP.width} ${MAP.height}" role="img" aria-label="World map with DNA counts in ${grouped.placed.length} ${grouped.placed.length === 1 ? "country" : "countries"}, each at the centre of its country. The same data is in the table.">
    <g class="map-land">${raw(land)}</g>${marks}</svg>`;
}

function nodeTable(nodes) {
  if (!nodes.length) return html`<p class="ex-empty">This observer has not seen any DNA yet.</p>`;
  const rows = nodes.slice(0, 500).map((n) => {
    const st = STATE[low(n.state)] || [String(n.state ?? "Unknown").slice(0, 20), ""];
    const caps = Array.isArray(n.capabilities) ? n.capabilities.filter((c) => typeof c === "string").join(", ").slice(0, 60) : "";
    return html`<tr><td data-label="DNA id" class="mono">${String(n.id ?? n.node ?? "").slice(0, 32)}</td><td data-label="Kind">${KIND[low(n.kind)] || String(n.kind ?? "Unknown").slice(0, 20)}</td>
      <td data-label="Capabilities">${caps || "\u2014"}</td>
      <td data-label="Version"><span class="ua">${String(n.version ?? "not reported").slice(0, 40)}</span></td>
      <td data-label="State"><span class="pill ${st[1]}">${st[0]}</span></td><td data-label="Last seen, to the hour">${utcHour(n.last_seen)}</td></tr>`;
  });
  return html`<div class="table-wrap"><table class="data" data-node-table><caption class="sr-only">Observed DNA: id, kind, capabilities, software version, state and the hour it was last seen. No IP addresses and no locations.</caption>
    <thead><tr><th scope="col">DNA id</th><th scope="col">Kind</th><th scope="col">Capabilities</th><th scope="col">Version</th><th scope="col">State</th><th scope="col">Last seen, to the hour</th></tr></thead>
    <tbody>${rows}</tbody></table></div>${nodes.length > 500 ? html`<p class="t-caption">Showing the first 500 of ${fmtInt(nodes.length)}.</p>` : ""}
    <p class="t-caption">No DNA is listed with a country or a position: the DNA software publishes neither for any single DNA.</p>`;
}

function countryTable(g) {
  if (!g.geo) return "";
  const rows = g.rows.slice(0, 250).map((c) => html`<tr><td data-label="Country"><span class="pm-flag" aria-hidden="true">${countryFlag(c.country)}</span> ${c.country}</td><td data-label="DNA counted" class="num">${fmtInt(c.nodes)}</td>
    <td data-label="On the map">${Number.isSafeInteger(c.lat) && Number.isSafeInteger(c.lon) ? "at the centre of the country" : "not drawn: no centre known"}</td></tr>`);
  return html`<h3 class="t-h3" data-geo-table>DNA counted per country</h3>${rows.length ? html`<div class="table-wrap"><table class="data"><caption class="sr-only">How many observed DNA this observer counts in each country. No count is tied to a DNA.</caption>
    <thead><tr><th scope="col">Country</th><th scope="col" class="num">DNA counted</th><th scope="col">On the map</th></tr></thead><tbody>${rows}</tbody></table></div>`
    : html`<p class="ex-empty">The observer has a country table and knows the country of none of the DNA it observes.</p>`}
    <p class="t-caption">${fmtInt(g.counted)} of ${fmtInt(g.total)} observed DNA have a known country; the others are not counted. ISO 3166-1 codes.</p>`;
}

/* ---- the 2D / 3D / Table switch ---- */
const box = document.querySelector("[data-map-views]");
const buttons = box ? [...box.querySelectorAll("[data-map-view]")] : [];
const panels = box ? [...box.querySelectorAll("[data-map-panel]")] : [];
let globe = null, globeTried = false, lastGrouped = null, view = "2d";

export function globeMarks(grouped) {
  const marks = grouped.placed.map((g) => ({ country: g.country, lat: g.lat, lon: g.lon, n: g.n, state: "on" }));
  if (grouped.nowhere) {
    // one mark for every few DNA without a known country, so the ring shows that they exist without pretending a place
    const count = Math.min(24, grouped.nowhere);
    for (let i = 0; i < count; i++) marks.push({ lat: null, lon: null, n: Math.ceil(grouped.nowhere / count), state: "off" });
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
  const legend = box.querySelector(".map-legend");
  if (legend) {
    legend.hidden = view === "table";
    for (const key of legend.querySelectorAll("[data-flat-key]")) key.hidden = view !== "2d" || !config.seed;
    for (const key of legend.querySelectorAll("[data-globe-key]")) key.hidden = view !== "3d";
  }
  if (view === "3d" && globe) globe.kick();
}

if (box) {
  box.classList.add("is-switched");
  const b3 = buttons.find((b) => b.getAttribute("data-map-view") === "3d");
  buttons.forEach((b) => b.addEventListener("click", () => show(b.getAttribute("data-map-view"))));
  // the live flat map is the first view; the globe is offered where it can run and created when first shown
  const can = fx.allowed() && supported();
  if (!can && b3) {
    b3.disabled = true;
    b3.title = "The 3D view needs WebGL and is off when effects are reduced. The 2D map and the table show the same data.";
  }
  show("2d");
}

let down = false;
const pmRoot = document.querySelector('[data-map-panel="2d"]');
const emptySlot = document.querySelector("[data-map-empty-slot]");
const pm = pmRoot && mapEl ? mountPulseMap(pmRoot, { compact: false, seed: config.seed || null }) : null;
if (pm) pm.event(null, lastTip());      // the heartbeat may have answered before this module ran

async function load(first) {
  if (first) { setHTML(healthEl, loading); setHTML(tableEl, loading); }
  const [h, m] = await Promise.all([get("/v1/health", { maxAge: 20000 }), get("/v1/netmap", { maxAge: 20000 })]);
  down = h.state !== "ok" || m.state !== "ok";
  setHTML(healthEl, h.state === "ok" ? healthBody(h.data) : unavailable("network health"));
  if (m.state === "ok") {
    const nodes = listOf(m.data, "nodes").items;
    const on = nodes.filter((n) => low(n.state) === "connected").length;
    lastGrouped = countryCounts(m.data, nodes.length);
    const g = lastGrouped;
    const credit = g.geo && typeof m.data.geography_attribution === "string" ? m.data.geography_attribution.slice(0, 200) : "";
    // nothing can be placed: say so in the map itself, never leave an unexplained empty picture
    const empty = g.total && !g.placed.length
      ? (g.geo
        ? html`<p class="map-empty" role="status" data-map-empty><b>No DNA count can be placed on the map.</b> This observer has a country table and knows no country with a centre for any of the ${fmtInt(g.total)} DNA it observes. Every DNA is listed in the table.</p>`
        : html`<p class="map-empty" role="status" data-map-empty><b>No DNA can be placed on the map.</b> This observer knows ${fmtInt(g.total)} DNA and publishes no countries: it runs without a country table, the default, and the DNA software never publishes a position. Every DNA is listed in the table and drawn on the outer ring of the globe.</p>`)
      : "";
    if (pm) { pm.update(mapModel(m.data, config.seed || null)); setHTML(emptySlot, empty); }
    else setHTML(mapEl, html`${empty}${world(g)}`);
    setHTML(tableEl, html`${countryTable(g)}<h3 class="t-h3">Observed DNA</h3>${nodeTable(nodes)}`);
    if (creditEl) { creditEl.textContent = credit ? "Country data: " + credit + "." : ""; creditEl.hidden = !credit; }
    if (globe) globe.setNodes(globeMarks(g));
    const obs = m.data.observer;
    const text = typeof obs === "string" ? obs : obs && typeof obs.note === "string" ? obs.note : "";
    const where = g.geo
      ? html` ${fmtInt(g.counted)} counted in ${fmtInt(g.rows.length)} ${g.rows.length === 1 ? "country" : "countries"}, drawn at the centre of each country${g.nowhere ? html`; ${fmtInt(g.nowhere)} without a known country or centre sit on the globe's outer ring` : ""}.`
      : g.nowhere ? html` None has a known location: the flat map leaves ${g.nowhere === 1 ? "it" : "them"} out, and the globe draws ${g.nowhere === 1 ? "it" : "them"} on its outer ring.` : "";
    setHTML(noteEl, html`<b>${fmtInt(g.total)} DNA observed, ${fmtInt(on)} of the listed connected.</b>${where} ${text ? html`Observer's note: ${text.slice(0, 300)}` : ""}`);
    if (globeNote) globeNote.textContent = "Drag or use the arrow keys to rotate. Select a country to centre it.";
  } else {
    const gone = whyUnavailable() === "no_answer";
    lastGrouped = countryCounts(null, 0);
    if (pm) { pm.update(mapModel(null, config.seed || null), gone ? "The seed DNA that serves this page did not answer, so no DNA and no line is drawn." : "The network has not launched, so there is no DNA to draw."); setHTML(emptySlot, ""); }
    else setHTML(mapEl, world(lastGrouped));
    setHTML(tableEl, unavailable("DNA Map", true));
    if (creditEl) { creditEl.textContent = ""; creditEl.hidden = true; }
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
  // a real event at the seed: a pulse on the flat map (and the tip it saw, under the map)
  if (pm) window.addEventListener("qbq-live", (e) => { if (e.detail) pm.event(e.detail.change, e.detail.tip); });
}
