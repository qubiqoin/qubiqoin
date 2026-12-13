/* The live DNA Map of the landing pages and of /network/: country counts as the seed DNA
   observes them, a line from each country to the seed, and a pulse on every real event this
   page sees.

   What each part is, and where it comes from:
     * the counts per country: /v1/netmap `countries` (how many observed DNA the node counts in
       each country, at the centre of that country in whole degrees; never a DNA's position);
     * "online": the entries of /v1/netmap `nodes` whose state is "connected"; "observed":
       `nodes_total`; "countries": the number of countries with a count;
     * the hub: the country of the seed DNA that serves this page (config.seed, written by the
       build for the project's API only, at the centre of that country). The lines join each
       country to it because the seed observes every one of these DNA through its own
       connections. Nothing else is drawn as a connection;
     * a pulse runs from the seed along every line when the heartbeat (site.js) sees a new block
       at the tip (large), or more transactions waiting in the seed's mempool (small): a DNA
       relays both to its peers. No pulse is ever made up, and none runs before the first change;
     * the credit: /v1/netmap `geography_attribution`, shown as the node sends it.
   When the API does not answer, the map shows the land and says so: no number, no line.

   Motion: pulses run only on an event, only while the tab is visible, and not at all with
   reduced motion or effects off (data-fx="low"), where the lines light up for a moment instead.
   The rest of the module is pure (no DOM at import) so the tests can check the mapping. */
import { listOf, html, raw, fmtInt, utc } from "./api.js";
import { MAP, project, landDots } from "./worldmap.js";

const low = (v) => (typeof v === "string" ? v.toLowerCase() : "");
const clampLat = (lat) => Math.max(MAP.latBottom, Math.min(MAP.latTop, lat));
const SVGNS = "http://www.w3.org/2000/svg";
const NETWORKS = { testnet: "Testnet", devnet: "Devnet" };
const ASPECT = 2.8;

/* The country counts of an observer with a country table, and what is left unplaced. A count is
   placed only at a centre the node sends; a country without one is listed, never guessed.
   `total` is every DNA the observer knows (nodes_total, not only the entries it lists). */
export function countryCounts(data, listed) {
  const geo = !!data && data.geography === "country";
  const total = Number.isSafeInteger(data && data.nodes_total) && data.nodes_total >= listed ? data.nodes_total : listed;
  const rows = geo ? listOf(data, "countries").items.filter((c) => typeof c.country === "string" && /^[A-Z]{2}$/.test(c.country) && Number.isSafeInteger(c.nodes) && c.nodes > 0) : [];
  const placed = [], unplacedCountries = [];
  let counted = 0;
  rows.forEach((c) => {
    counted += c.nodes;
    const lat = Number.isSafeInteger(c.lat) ? c.lat : null, lon = Number.isSafeInteger(c.lon) ? c.lon : null;
    if (lat !== null && lon !== null && lat >= -90 && lat <= 90 && lon >= -180 && lon <= 180) placed.push({ country: c.country, lat, lon, n: c.nodes });
    else unplacedCountries.push({ country: c.country, n: c.nodes });
  });
  const nowhere = Math.max(0, total - placed.reduce((a, c) => a + c.n, 0));
  return { geo, total, rows, placed, unplacedCountries, counted: Math.min(counted, total), nowhere };
}

/* The seed's place from the build's configuration, or null. */
export function seedPoint(seed) {
  if (!seed || typeof seed.country !== "string" || !/^[A-Z]{2}$/.test(seed.country)) return null;
  const { lat, lon } = seed;
  if (!Number.isSafeInteger(lat) || !Number.isSafeInteger(lon) || lat < -90 || lat > 90 || lon < -180 || lon > 180) return null;
  const [x, y] = project(lon, clampLat(lat));
  return { country: seed.country, lat, lon, x, y };
}

/* A curved line from a to b (map units): a quadratic Bézier that bows upwards by a quarter of
   its length. Returns the path and the three points, so a pulse can follow it exactly. */
export function arc(a, b) {
  const dx = b.x - a.x, dy = b.y - a.y, len = Math.hypot(dx, dy);
  let nx = len ? -dy / len : 0, ny = len ? dx / len : 0;
  if (ny > 0) { nx = -nx; ny = -ny; }
  const bow = Math.min(60, len * 0.25);
  const c = { x: (a.x + b.x) / 2 + nx * bow, y: (a.y + b.y) / 2 + ny * bow };
  const f = (v) => v.toFixed(1);
  return { p0: { x: a.x, y: a.y }, p1: c, p2: { x: b.x, y: b.y }, len, d: `M${f(a.x)} ${f(a.y)}Q${f(c.x)} ${f(c.y)} ${f(b.x)} ${f(b.y)}` };
}
export function pointOn(l, t) {
  const u = 1 - t;
  return { x: u * u * l.p0.x + 2 * u * t * l.p1.x + t * t * l.p2.x, y: u * u * l.p0.y + 2 * u * t * l.p1.y + t * t * l.p2.y };
}

/* /v1/netmap and the seed -> everything the map draws. state:
     unavailable  no answer (data is null)
     nogeo        the observer publishes no countries
     noplace      it has a country table but no count with a centre
     ok           counts to draw */
export function mapModel(data, seed) {
  if (!data || typeof data !== "object") return { state: "unavailable", places: [], links: [], hub: seedPoint(seed) };
  const nodes = listOf(data, "nodes").items;
  const online = nodes.filter((n) => low(n.state) === "connected").length;
  const g = countryCounts(data, nodes.length);
  const hub = seedPoint(seed);
  const places = g.placed.map((c) => {
    const [x, y] = project(c.lon, clampLat(c.lat));
    return { country: c.country, n: c.n, lat: c.lat, lon: c.lon, x, y, atHub: !!hub && c.country === hub.country };
  }).sort((a, b) => b.n - a.n || (a.country < b.country ? -1 : 1));
  const links = hub ? places.filter((p) => !p.atHub).map((p) => ({ country: p.country, n: p.n, ...arc(hub, p) })) : [];
  return {
    state: !g.geo ? "nogeo" : places.length ? "ok" : "noplace",
    online, listed: nodes.length, total: g.total, partial: g.total > nodes.length,
    countries: g.rows.length, counted: g.counted, nowhere: g.nowhere,
    places, unplaced: g.unplacedCountries, hub, links,
    attribution: g.geo && typeof data.geography_attribution === "string" ? data.geography_attribution.slice(0, 200) : "",
    network: typeof data.network === "string" ? data.network : null,
  };
}

const many = (n, one, more) => fmtInt(n) + " " + (n === 1 ? one : more);

/* The headline: "29 DNAs online in 11 countries", or, when not every observed DNA is online or
   has a known country, "29 DNAs online" with what the countries cover after it. null without data. */
export function headline(m) {
  if (!m || m.state === "unavailable") return null;
  const big = (m.partial ? "at least " : "") + many(m.online, "DNA", "DNAs") + " online";
  if (m.state === "nogeo") return { big, rest: " \u00b7 " + many(m.total, "DNA", "DNAs") + " observed; this observer publishes no countries" };
  const where = many(m.countries, "country", "countries");
  if (!m.partial && m.online === m.total && m.counted === m.total) return { big: big + " in " + where, rest: "" };
  return { big, rest: " \u00b7 " + many(m.total, "DNA", "DNAs") + " observed" + (m.counted === m.total ? " in " + where : ", " + fmtInt(m.counted) + " of them in " + where) };
}

/* The part of the world the map shows. The full map on /network/; on a landing page the box
   around the seed and every placed country, so the counts are larger, never cutting one off. */
export function frame(m, compact) {
  const full = { x: 0, y: 0, w: MAP.width, h: MAP.height };
  const pts = [...(m.places || []), ...(m.hub ? [m.hub] : [])];
  if (!compact || pts.length < 2) return full;
  const xs = pts.map((p) => p.x), ys = pts.map((p) => p.y);
  let w = Math.max(Math.max(...xs) - Math.min(...xs) + 90, 380);
  let h = Math.max(Math.max(...ys) - Math.min(...ys) + 80, w / ASPECT);
  w = Math.min(MAP.width, Math.max(w, h * ASPECT));
  h = Math.min(MAP.height, w / ASPECT);
  const cx = (Math.max(...xs) + Math.min(...xs)) / 2, cy = (Math.max(...ys) + Math.min(...ys)) / 2;
  const x = Math.max(0, Math.min(MAP.width - w, cx - w / 2)), y = Math.max(0, Math.min(MAP.height - h, cy - h / 2 - 6));
  return { x: +x.toFixed(1), y: +y.toFixed(1), w: +w.toFixed(1), h: +h.toFixed(1) };
}

export const radius = (n) => Math.min(9, 2.6 + Math.sqrt(n) * 1.5);
export function countryFlag(cc) {
  return typeof cc === "string" && /^[A-Z]{2}$/.test(cc)
    ? String.fromCodePoint(...Array.from(cc, c => 0x1f1e6 + c.charCodeAt(0) - 65)) : "";
}
/* A label is the count (digits are of one width) and then the country code. */
const countWidth = (n, fs) => fmtInt(n).length * fs * 0.62;
export const labelWidth = (p, fs) => countWidth(p.n, fs) + fs * 2 + p.country.length * fs * 0.72 + 2;

/* The size of the labels in map units, so that they show at about `target` CSS pixels on a picture
   `px` pixels wide, within limits that keep them in proportion to the map. */
export function labelSize(v, compact, px) {
  const width = Math.max(240, px || (compact ? 560 : 1150));
  const fs = v.w * (compact ? 11.5 : 13) / width;
  return +Math.min(v.w / 24, Math.max(v.w / 90, fs)).toFixed(2);
}

/* Where each label goes: to the right, left, above or below its mark, wherever it overlaps no
   other label and no mark; the largest counts first. A label that fits nowhere is left out of the
   picture (the list under the map has every count). Returns Map(country -> {x, y}) in map units. */
export function placeLabels(places, hub, fs, view) {
  const boxes = [], out = new Map();
  const hit = (b) => boxes.some((o) => b.x < o.x + o.w && b.x + b.w > o.x && b.y < o.y + o.h && b.y + b.h > o.y);
  const inside = (b) => !view || (b.x >= view.x + 2 && b.x + b.w <= view.x + view.w - 2 && b.y >= view.y + 2 && b.y + b.h <= view.y + view.h - 2);
  places.forEach((p) => { const r = radius(p.n) + 1; boxes.push({ x: p.x - r, y: p.y - r, w: 2 * r, h: 2 * r }); });
  if (hub) {
    const r = 9, w = 4.2 * fs * 0.6 + 2;
    boxes.push({ x: hub.x - r, y: hub.y - r, w: 2 * r, h: 2 * r });
    const tries = [{ x: hub.x - w / 2, y: hub.y + r + 1 }, { x: hub.x - w / 2, y: hub.y - r - 1 - fs }, { x: hub.x + r + 1, y: hub.y - fs / 2 }, { x: hub.x - r - 1 - w, y: hub.y - fs / 2 }];
    const hb = tries.map((t) => ({ ...t, w, h: fs })).find((b) => !hit(b) && inside(b));
    if (hb) { boxes.push(hb); out.set("@hub", { x: hb.x + 1, y: hb.y + fs * 0.82 }); }
  }
  for (const p of places) {
    const w = labelWidth(p, fs), h = fs, r = radius(p.n) + 2;
    const tries = [
      { x: p.x + r, y: p.y - h / 2 }, { x: p.x - r - w, y: p.y - h / 2 },
      { x: p.x - w / 2, y: p.y - r - h }, { x: p.x - w / 2, y: p.y + r },
    ];
    for (const t of tries) {
      const b = { x: t.x, y: t.y, w, h };
      if (!hit(b) && inside(b)) { boxes.push(b); out.set(p.country, { x: b.x + 1, y: b.y + h * 0.82 }); break; }
    }
  }
  return out;
}

/* The picture, as markup (html`` escapes the codes, which passed /^[A-Z]{2}$/ anyway). */
export function mapSvg(m, { compact = false, names = (c) => c, px = 0 } = {}) {
  const v = frame(m, compact);
  const fs = labelSize(v, compact, px);
  const land = landDots().filter(([x, y]) => x >= v.x - 2 && x <= v.x + v.w + 2 && y >= v.y - 2 && y <= v.y + v.h + 2)
    .map(([x, y]) => `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="1.5"/>`).join("");
  const f = (n) => n.toFixed(1);
  const labels = m.state === "ok" ? placeLabels(m.places, m.hub, fs, v) : new Map();
  const maxN = Math.max(1, ...m.places.map((p) => p.n));
  const links = m.links.map((l) => {
    const w = 0.7 + Math.log2(1 + l.n) * 0.45, o = 0.35 + 0.5 * Math.log2(1 + l.n) / Math.log2(1 + maxN);
    return html`<path class="pm-glow" d="${l.d}" stroke-width="${(w * 4).toFixed(2)}"/><path class="pm-link" data-country="${l.country}" d="${l.d}" stroke-width="${w.toFixed(2)}" opacity="${o.toFixed(2)}"/>`;
  });
  const top = new Set(m.places.slice(0, 3).map((p) => p.country));
  const marks = m.places.map((p) => {
    const r = radius(p.n), at = labels.get(p.country), t = top.has(p.country) ? " pm-top" : "";
    const label = at
      ? html`<text class="pm-n${t}" x="${f(at.x)}" y="${f(at.y)}" font-size="${fs}">${fmtInt(p.n)}</text><text class="pm-cc${t}" x="${f(at.x + countWidth(p.n, fs) + fs * 0.35)}" y="${f(at.y)}" font-size="${fs}">${p.country}</text><text class="pm-cc pm-flag${t}" x="${f(at.x + countWidth(p.n, fs) + fs * 2)}" y="${f(at.y)}" font-size="${fs}">${countryFlag(p.country)}</text>`
      : html`<text class="pm-n pm-off" x="${f(p.x)}" y="${f(p.y)}" font-size="${fs}">${fmtInt(p.n)}</text>`;
    return html`<g class="map-node on${p.atHub ? " at-hub" : ""}" data-country="${p.country}"><circle class="map-halo" cx="${f(p.x)}" cy="${f(p.y)}" r="${f(r + 3.5)}"/><circle class="pm-dot" cx="${f(p.x)}" cy="${f(p.y)}" r="${f(r)}"/>${label}<title>${fmtInt(p.n)} DNA counted in ${p.country}. ${names(p.country)}: the mark is at the centre of the country, not at any DNA.</title></g>`;
  });
  const h = m.hub;
  const hubAt = labels.get("@hub");
  const hub = h && m.state !== "unavailable" ? html`<g class="map-hub" data-country="${h.country}"><circle class="pm-ripple" cx="${f(h.x)}" cy="${f(h.y)}" r="7"/><circle class="pm-hub-ring" cx="${f(h.x)}" cy="${f(h.y)}" r="9"/><circle class="pm-hub-core" cx="${f(h.x)}" cy="${f(h.y)}" r="4.2"/>${hubAt
    ? html`<text class="pm-hub-label" x="${f(hubAt.x)}" y="${f(hubAt.y)}" font-size="${fs}">Seed</text>` : ""}<title>The seed DNA that serves this page, in ${names(h.country)} (${h.country}). Every line ends here: the seed observes each of these DNA through its own connections.</title></g>` : "";
  const count = m.places.length;
  const label = m.state === "unavailable" ? "World map. No DNA is drawn: there is no data."
    : `World map with DNA counts in ${count} ${count === 1 ? "country" : "countries"} at the centre of each country${h && m.links.length ? ", each joined by a line to the seed DNA in " + names(h.country) : ""}. The list under the map has every count.`;
  return html`<svg class="map-svg pm-svg${compact ? " is-compact" : ""}" viewBox="${f(v.x)} ${f(v.y)} ${f(v.w)} ${f(v.h)}" preserveAspectRatio="xMidYMid meet" role="img" aria-label="${label}" data-fs="${fs}">
    <g class="map-land">${raw(land)}</g><g class="pm-links">${links}</g><g class="pm-pulses"></g>${hub}<g class="pm-marks">${marks}</g></svg>`;
}

/* ------------------------------------------------------------------ the live part (DOM) */

function regionNames() {
  try {
    const d = new Intl.DisplayNames(["en"], { type: "region" });
    return (c) => { try { const n = d.of(c); return n && n !== c ? n : c; } catch (e) { return c; } };
  } catch (e) { return (c) => c; }
}

const easeInOut = (t) => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);

/* Mounts the map into `root`, which holds:
     [data-pm-stage]   where the picture goes (required)
     [data-pm-head]    the headline      [data-pm-chips]  the list of counts
     [data-pm-tick]    the last event    [data-pm-credit] the credit of the country data
     [data-pm-cap]     the caption, which names the seed's country
   Returns { update(model, why), event(change, tip) }. */
export function mountPulseMap(root, { compact = false, seed = null, unavailableText = "" } = {}) {
  const $ = (sel) => (root.matches && root.matches(sel) ? root : root.querySelector(sel));
  const stage = $("[data-pm-stage]"), headEl = $("[data-pm-head]"), chipsEl = $("[data-pm-chips]");
  const tickEl = $("[data-pm-tick]"), creditEl = $("[data-pm-credit]"), capEl = $("[data-pm-cap]");
  const names = regionNames();
  const hubPoint = seedPoint(seed);
  const still = () => document.documentElement.getAttribute("data-fx") === "low" || !!(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
  let model = null, svg = null, pulses = [], raf = 0, lastTip = null, lastEvent = null, lastSig = "", drawnAt = 0;
  // the labels are sized for the width the picture was drawn at: a much wider or narrower screen draws it again
  let resizeTimer = 0;
  window.addEventListener("resize", () => {
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(() => {
      const w = stage.clientWidth;
      if (model && drawnAt && Math.abs(w - drawnAt) / drawnAt > 0.15) { lastSig = ""; update(model); }
    }, 250);
  });

  if (capEl && hubPoint) {
    capEl.textContent = "Lines join each country to the seed DNA in " + names(hubPoint.country) +
      ", which observes these DNA through its own connections. Pulses are real events at the seed, relayed to its peers: a new block (large), new waiting transactions (small).";
  }

  function paintTick() {
    if (!tickEl) return;
    if (!model || model.state === "unavailable") { tickEl.textContent = ""; return; }
    const parts = [];
    if (model.network && model.network !== "mainnet") parts.push((NETWORKS[model.network] || "Unknown network") + " data, not mainnet");
    if (lastTip) parts.push("Tip: block " + fmtInt(lastTip.height));
    if (lastEvent) parts.push(lastEvent);
    else if (lastTip) parts.push("waiting for the next block");
    tickEl.textContent = parts.join(" \u00b7 ");
  }

  function update(m, why) {
    model = m;
    // the picture is drawn again only when what it shows changed, so a pulse in flight is not cut off
    const sig = JSON.stringify([m.state, m.places.map((p) => [p.country, p.n]), m.hub ? m.hub.country : null]);
    if (sig !== lastSig || !svg || !svg.isConnected) {
      lastSig = sig;
      drawnAt = stage.clientWidth;
      stage.innerHTML = String(mapSvg(m, { compact, names, px: drawnAt }));
      svg = stage.querySelector("svg");
      pulses = [];
      if (raf) { cancelAnimationFrame(raf); raf = 0; }
    }
    const hl = headline(m);
    if (headEl) {
      headEl.textContent = "";
      if (hl) {
        const b = document.createElement("b");
        b.className = "pm-big tnum";
        b.textContent = hl.big;
        headEl.append(b);
        if (hl.rest) { const s = document.createElement("span"); s.textContent = hl.rest; headEl.append(s); }
      } else {
        const b = document.createElement("b");
        b.className = "pm-big pm-none";
        b.textContent = "Network data unavailable";
        const s = document.createElement("span");
        s.textContent = " " + (why || unavailableText);
        headEl.append(b, s);
      }
      root.setAttribute("data-pm-state", m.state);
    }
    if (chipsEl) {
      chipsEl.textContent = "";
      const rows = [...m.places.map((p) => ({ ...p, on: true })), ...(m.unplaced || []).map((p) => ({ ...p, on: false }))];
      const limit = compact ? 8 : rows.length;
      rows.slice(0, limit).forEach((p) => {
        const li = document.createElement("li");
        if (!p.on) li.className = "off";
        const n = document.createElement("b"); n.className = "tnum"; n.textContent = fmtInt(p.n);
        const name = document.createElement("span"); name.textContent = names(p.country);
        const cc = document.createElement("em"); cc.textContent = p.country;
        li.title = fmtInt(p.n) + " DNA counted in " + names(p.country) + (p.on ? "" : "; no centre is known, so it is not drawn");
        const flag = document.createElement("span"); flag.className = "pm-flag";
        flag.textContent = countryFlag(p.country); flag.setAttribute("aria-hidden", "true");
        li.append(flag, n, name, cc);
        chipsEl.append(li);
      });
      if (rows.length > limit) {
        const li = document.createElement("li");
        li.className = "more";
        li.textContent = "+" + fmtInt(rows.length - limit) + " more";
        chipsEl.append(li);
      }
      chipsEl.hidden = rows.length === 0;
    }
    if (creditEl) {
      creditEl.textContent = m.attribution ? "Country data: " + m.attribution + "." : "";
      creditEl.hidden = !m.attribution;
    }
    paintTick();
  }

  function frameStep(now) {
    raf = 0;
    if (!svg || !pulses.length) return;
    const layer = svg.querySelector(".pm-pulses");
    pulses = pulses.filter((p) => {
      const t = (now - p.start) / p.dur;
      if (t < 0) return true;
      if (t >= 1) {
        p.els.forEach((e) => e.remove());
        const node = svg.querySelector(`.map-node[data-country="${p.country}"]`);
        if (node && !node.classList.contains("pm-hit")) { node.classList.add("pm-hit"); setTimeout(() => node.classList.remove("pm-hit"), 900); }
        return false;
      }
      if (!p.els.length) {
        for (let i = 0; i < 3; i++) {
          const c = document.createElementNS(SVGNS, "circle");
          c.setAttribute("class", "pm-pulse " + p.kind + (i ? " tail" : ""));
          c.setAttribute("r", String((p.kind === "block" ? 2.6 : 1.7) * (1 - i * 0.28)));
          layer.append(c);
          p.els.push(c);
        }
      }
      p.els.forEach((c, i) => {
        const at = pointOn(p.link, easeInOut(Math.max(0, t - i * 0.035)));
        c.setAttribute("cx", at.x.toFixed(1));
        c.setAttribute("cy", at.y.toFixed(1));
        const fade = t < 0.1 ? t / 0.1 : t > 0.85 ? (1 - t) / 0.15 : 1;
        c.setAttribute("opacity", (fade * (1 - i * 0.3)).toFixed(2));
      });
      return true;
    });
    if (pulses.length) raf = requestAnimationFrame(frameStep);
  }

  function light(kind) {
    if (!svg) return;
    const cls = kind === "block" ? "is-lit-block" : "is-lit-tx";
    svg.classList.remove(cls);
    void svg.getBoundingClientRect();
    svg.classList.add(cls);
    setTimeout(() => svg && svg.classList.remove(cls), 1400);
  }

  /* One real event: a block (n = how many) or new transactions (n = how many more wait). */
  function pulse(kind, n) {
    if (!svg || !model || model.state !== "ok" || document.hidden) return;
    light(kind);
    if (still()) return;
    const now = performance.now(), waves = kind === "block" ? 1 : Math.min(3, Math.max(1, n));
    const ms = model.links.slice(0, 40);
    for (let w = 0; w < waves; w++) {
      ms.forEach((link) => {
        const dur = kind === "block" ? 1100 + link.len * 1.4 : 800 + link.len * 1.0;
        pulses.push({ link, country: link.country, kind, start: now + w * 260, dur, els: [] });
      });
    }
    if (pulses.length > 400) pulses.splice(0, pulses.length - 400).forEach((p) => p.els.forEach((e) => e.remove()));
    if (!raf) raf = requestAnimationFrame(frameStep);
  }

  /* A change of the tip, from the heartbeat. */
  function event(change, tip) {
    if (tip) lastTip = tip;
    if (change && !change.first) {
      const at = utc(Date.now() / 1000).slice(11, 19) + " UTC";
      if (change.tip) {
        lastEvent = (change.reorg ? "the tip block was replaced" : change.blocks > 1 ? fmtInt(change.blocks) + " new blocks" : "new block") + " seen " + at;
        pulse("block", Math.max(1, change.blocks));
      } else if (change.newTxs > 0) {
        lastEvent = many(change.newTxs, "new transaction", "new transactions") + " waiting, seen " + at;
        pulse("tx", change.newTxs);
      }
    }
    paintTick();
  }

  return { update, event, pulse, get model() { return model; } };
}
