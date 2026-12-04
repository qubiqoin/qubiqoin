/* /network/: the health dashboard (/v1/health) and the DNA Map (/v1/netmap): a 2D map
   and, with the same data, an accessible table.

   No IP address appears anywhere: the API does not send one, and this page shows only the
   keyed id, kind, version, country, rounded position and state it does send. One observer
   does not see the whole network, and the page says so. */
import { config, get, listOf, html, raw, setHTML, fmtInt, ago, num } from "./api.js";
import { healthBody } from "./explorer.js";
import { MAP, project, landDots } from "./worldmap.js";

const healthEl = document.getElementById("health");
const mapEl = document.getElementById("dnaMap");
const tableEl = document.getElementById("dnaTable");
const noteEl = document.getElementById("dnaNote");

const KIND = { full: "Full DNA", light: "Light DNA", archive: "Archive DNA", pruned: "Pruned DNA", seed: "Seed DNA", relay: "Relay DNA", unknown: "Unknown" };
const STATE = { connected: ["Connected", "ok"], stale: ["Stale", "warn"], offline: ["Offline", ""] };
/* Kind and state are compared in lower case, and the keyed id may be called `id` or `node`:
   the API contract and the networking crate's own view differ in exactly that. */
const low = (v) => (typeof v === "string" ? v.toLowerCase() : "");

function unavailable(what, deep) {
  const text = config.launched
    ? "The DNA that serves this site did not answer, so " + what + " cannot be shown. Nothing is shown rather than old or invented data."
    : "Pre-launch: the QUBIQOIN Network has not launched, so there is no " + what + " to show yet.";
  // the heading level follows the section the box sits in
  return deep
    ? html`<div class="state-box" role="status"><h4 class="t-h3">Network data unavailable</h4><p>${text}</p></div>`
    : html`<div class="state-box" role="status"><h3 class="t-h3">Network data unavailable</h3><p>${text}</p></div>`;
}
const loading = html`<div class="state-box" role="status" aria-busy="true"><span class="skel state-skel">Loading</span><span class="skel state-skel short">Loading</span></div>`;

function world(nodes) {
  const land = landDots().map(([x, y]) => `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="1.5"/>`).join("");
  // DNA at the same rounded position are drawn as one mark with a count.
  const groups = new Map();
  nodes.forEach((n) => {
    const lat = num(n.lat), lon = num(n.lon);
    if (lat === null || lon === null || lat < -90 || lat > 90 || lon < -180 || lon > 180) return;
    const key = lat.toFixed(1) + "," + lon.toFixed(1);
    const g = groups.get(key) || { lat, lon, n: 0, connected: 0 };
    g.n += 1;
    if (low(n.state) === "connected") g.connected += 1;
    groups.set(key, g);
  });
  const marks = [...groups.values()].map((g) => {
    const [x, y] = project(g.lon, Math.max(MAP.latBottom, Math.min(MAP.latTop, g.lat)));
    const r = Math.min(11, 4 + Math.sqrt(g.n) * 1.6);
    return html`<g class="map-node ${g.connected ? "on" : "off"}"><circle class="map-halo" cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${(r + 4).toFixed(1)}"/><circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${r.toFixed(1)}"/>
      ${g.n > 1 ? html`<text x="${x.toFixed(1)}" y="${(y + 3.2).toFixed(1)}" text-anchor="middle">${g.n}</text>` : ""}
      <title>${g.n} DNA near ${g.lat.toFixed(0)}\u00b0, ${g.lon.toFixed(0)}\u00b0 (${g.connected} connected)</title></g>`;
  });
  return html`<svg class="map-svg" viewBox="0 0 ${MAP.width} ${MAP.height}" role="img" aria-label="World map with ${groups.size} positions of observed DNA. The same data is in the table below.">
    <g class="map-land">${raw(land)}</g>${marks}</svg>`;
}

function table(nodes) {
  if (!nodes.length) return html`<p class="ex-empty">This observer has not seen any DNA yet.</p>`;
  const rows = nodes.slice(0, 500).map((n) => {
    const st = STATE[low(n.state)] || [String(n.state ?? "Unknown").slice(0, 20), ""];
    const country = typeof n.country === "string" && /^[A-Za-z]{2}$/.test(n.country) ? n.country.toUpperCase() : "not known";
    const pos = num(n.lat) !== null && num(n.lon) !== null ? "shown, rounded" : "not shown";
    return html`<tr><td data-label="DNA id" class="mono">${String(n.id ?? n.node ?? "").slice(0, 32)}</td><td data-label="Kind">${KIND[low(n.kind)] || String(n.kind ?? "Unknown").slice(0, 20)}</td>
      <td data-label="Version"><span class="ua">${String(n.version ?? "").slice(0, 40)}</span></td><td data-label="Country">${country}</td><td data-label="Position">${pos}</td>
      <td data-label="State"><span class="pill ${st[1]}">${st[0]}</span></td><td data-label="Last seen">${ago(n.last_seen)}</td></tr>`;
  });
  return html`<div class="table-wrap"><table class="data"><caption class="sr-only">Observed DNA: id, kind, software version, country, position and state. No IP addresses.</caption>
    <thead><tr><th scope="col">DNA id</th><th scope="col">Kind</th><th scope="col">Version</th><th scope="col">Country</th><th scope="col">Position</th><th scope="col">State</th><th scope="col">Last seen</th></tr></thead>
    <tbody>${rows}</tbody></table></div>${nodes.length > 500 ? html`<p class="t-caption">Showing the first 500 of ${fmtInt(nodes.length)}.</p>` : ""}`;
}

async function load(first) {
  if (first) { setHTML(healthEl, loading); setHTML(tableEl, loading); }
  const [h, m] = await Promise.all([get("/v1/health", { maxAge: 20000 }), get("/v1/netmap", { maxAge: 20000 })]);
  setHTML(healthEl, h.state === "ok" ? healthBody(h.data) : unavailable("network health"));
  if (m.state === "ok") {
    const nodes = listOf(m.data, "nodes").items;
    const on = nodes.filter((n) => low(n.state) === "connected").length;
    setHTML(mapEl, world(nodes));
    setHTML(tableEl, table(nodes));
    const obs = m.data.observer;
    const text = typeof obs === "string" ? obs : obs && typeof obs.note === "string" ? obs.note : "";
    setHTML(noteEl, html`<b>${fmtInt(nodes.length)} DNA observed, ${fmtInt(on)} connected.</b> ${text ? html`Observer's note: ${text.slice(0, 300)}` : ""}`);
  } else {
    setHTML(mapEl, world([]));
    setHTML(tableEl, unavailable("DNA Map", true));
    setHTML(noteEl, html`No DNA is drawn: ${config.launched ? "the observer did not answer." : "the network has not launched."}`);
  }
}

if (healthEl && mapEl) {
  load(true);
  setInterval(() => { if (!document.hidden) load(false); }, 60000);
}
