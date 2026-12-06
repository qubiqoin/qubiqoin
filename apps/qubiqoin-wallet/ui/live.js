/* QUBIQOIN Wallet: the live data the dashboard and the DNA Map share.

     * One poller of /api/dashboard (the node's statistics, last blocks, mempool and network
       map, cached by the wallet's server), running only while something that shows it is on
       screen, and never while the window is hidden.
     * Events, each a real one: a new block (the tip height the DNA reports went up) and a new
       transaction (an id the mempool did not hold at the last look). Nothing is made up to
       keep the picture moving; when nothing happens, nothing moves.
     * The history of the hashrate the miner measured and of the cards' telemetry, kept in this
       window only (the server keeps none), for a few hours. */

const HOURS = 6;
const KEEP_MS = HOURS * 3600 * 1000;
const MAX_POINTS = 6000;
const STORE_KEY = "qbq-dash-history-v1";

let api = null;
let data = null;            // the last answer of /api/dashboard
let timer = 0, inFlight = false, range = "24h";
const wants = new Map();    // who needs the data: name -> poll interval in ms
const dataSubs = new Set();
const eventSubs = new Set();
const recent = [];          // the last real events, newest first, for the "Live" lists

let knownTx = null;         // short ids in the mempool at the last look
let newestTx = 0;           // the latest `added` time seen
let tipSeen = null;         // the tip height at the last look

export const history = { hashrate: [], gpus: {}, network: "" };

function now() { return Date.now(); }

/* ---------------------------------------------------------------- history */

function trim(list) {
  const cut = now() - KEEP_MS;
  let i = 0;
  while (i < list.length && list[i][0] < cut) i++;
  if (i) list.splice(0, i);
  if (list.length > MAX_POINTS) list.splice(0, list.length - MAX_POINTS);
}
let lastSave = 0;
function save() {
  if (now() - lastSave < 60000) return;
  lastSave = now();
  try { sessionStorage.setItem(STORE_KEY, JSON.stringify(history)); } catch (e) { /* full or private: kept in memory */ }
}
function load(network) {
  try {
    const h = JSON.parse(sessionStorage.getItem(STORE_KEY) || "null");
    if (h && h.network === network && Array.isArray(h.hashrate)) {
      history.hashrate = h.hashrate.filter((p) => Array.isArray(p) && p.length === 2);
      history.gpus = h.gpus && typeof h.gpus === "object" ? h.gpus : {};
      trim(history.hashrate);
      for (const g of Object.values(history.gpus)) for (const k of Object.keys(g)) trim(g[k]);
    }
  } catch (e) { /* nothing kept */ }
  history.network = network;
}

let lastRate = null, lastUptime = null, wasMining = false, lastTelemetry = null;
/* Every state the page polls passes here: a new hashrate report is one point. */
function onState(S) {
  if (!S || !S.app) return;
  if (history.network !== S.app.network) { history.hashrate = []; history.gpus = {}; load(S.app.network); }
  const m = S.miner;
  const mining = m && m.phase === "mining" && m.hashrate_hs > 0;
  if (mining && (m.hashrate_hs !== lastRate || m.uptime_secs !== lastUptime)) {
    history.hashrate.push([now(), m.hashrate_hs]);
    lastRate = m.hashrate_hs; lastUptime = m.uptime_secs;
    trim(history.hashrate);
  } else if (!mining && wasMining) {
    // The miner stopped searching: the line breaks here instead of joining across the pause.
    history.hashrate.push([now(), null]);
    lastRate = null;
  }
  wasMining = !!mining;
  if (m && m.telemetry_at && m.telemetry_at !== lastTelemetry) {
    lastTelemetry = m.telemetry_at;
    for (const g of m.gpus || []) {
      const key = String(g.index);
      const s = history.gpus[key] || (history.gpus[key] = { temperature: [], power: [] });
      s.temperature.push([now(), g.temperature_c]);
      s.power.push([now(), g.power_w]);
      trim(s.temperature); trim(s.power);
    }
  }
  // A new block: the tip the DNA reports moved up.
  const tip = S.chain ? S.chain.node_height : null;
  if (tip !== null && tip !== undefined) {
    if (tipSeen !== null && tip > tipSeen) emit({ kind: "block", height: tip, count: tip - tipSeen });
    tipSeen = tip;
  }
  save();
}

/* ---------------------------------------------------------------- events */

function emit(ev) {
  ev.at = now();
  recent.unshift(ev);
  if (recent.length > 30) recent.length = 30;
  for (const f of eventSubs) { try { f(ev); } catch (e) { console.error(e); } }
}
export function onEvent(f) { eventSubs.add(f); return () => eventSubs.delete(f); }
export function recentEvents() { return recent.slice(); }

/* ---------------------------------------------------------------- the poller */

function interval() {
  let ms = Infinity;
  for (const v of wants.values()) ms = Math.min(ms, v);
  return ms;
}
async function poll() {
  timer = 0;
  if (!wants.size || document.hidden || !api) return;
  if (!inFlight) {
    inFlight = true;
    try {
      const d = await api("/api/dashboard?range=" + encodeURIComponent(range));
      data = d;
      if (d && d.mempool && Array.isArray(d.mempool.recent)) {
        const ids = new Set(d.mempool.recent.map((t) => t.id));
        const newest = d.mempool.recent.reduce((a, t) => Math.max(a, t.added || 0), 0);
        if (knownTx) {
          // The list holds the newest entries only. An id it did not hold that was added no
          // earlier than the newest one seen before arrived since; an older one only moved up
          // because a block took newer ones.
          const fresh = d.mempool.recent.filter((t) => !knownTx.has(t.id) && (t.added || 0) >= newestTx);
          if (fresh.length) emit({ kind: "tx", count: fresh.length, size: fresh.reduce((a, t) => a + (t.size || 0), 0) });
        }
        knownTx = ids;
        newestTx = Math.max(newestTx, newest);
      }
      for (const f of dataSubs) { try { f(d); } catch (e) { console.error(e); } }
    } catch (e) { /* the next look tries again */ }
    inFlight = false;
  }
  arm();
}
function arm() {
  clearTimeout(timer); timer = 0;
  if (!wants.size || document.hidden) return;
  timer = setTimeout(poll, interval());
}
document.addEventListener("visibilitychange", () => { if (!document.hidden && wants.size) { clearTimeout(timer); timer = setTimeout(poll, 50); } });

/* `name` needs the data every `ms` (or no longer, with `ms` null). */
export function want(name, ms) {
  const before = wants.size;
  if (ms) wants.set(name, ms); else wants.delete(name);
  if (wants.size && (!before || !timer)) { clearTimeout(timer); timer = setTimeout(poll, data ? 300 : 0); }
  if (!wants.size) { clearTimeout(timer); timer = 0; }
}
export function onData(f) { dataSubs.add(f); if (data) f(data); return () => dataSubs.delete(f); }
export function current() { return data; }
export function setRange(r) { if (r !== range) { range = r; if (wants.size) { clearTimeout(timer); timer = setTimeout(poll, 0); } } }
export function currentRange() { return range; }

export function initLive(ctx) {
  api = ctx.api;
  ctx.onState(onState);
}
