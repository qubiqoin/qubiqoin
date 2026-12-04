/* The QBQ price card: one component for both landing pages and /market/.

   It draws the state derived by price-state.js and nothing more. A best bid or ask is always
   labelled as such and never shown as "the price". Every value from the API is escaped by the
   html tag. Other modules (the calculator) read the same state through onPrice(). */
import { config, get, whyUnavailable, html, setHTML, fmtBTC, fmtInt, fmtDuration, utc } from "./api.js";
import { derivePrice, CONFIDENCE_LABEL } from "./price-state.js";

const POLL_MS = 60000;
let current = { state: "loading" };
const listeners = new Set();

export function priceState() { return current; }
export function onPrice(fn) { listeners.add(fn); fn(current); return () => listeners.delete(fn); }

function usd(v) {
  if (!(v > 0)) return "\u2014";
  if (v >= 1) return "$" + v.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  if (v >= 0.0001) return "$" + v.toLocaleString("en-US", { maximumSignificantDigits: 4 });
  return "less than $0.0001";
}
export function fmtUsd(v) { return usd(v); }

const marketHref = (config.site === "com" ? "" : config.sites.com) + "/market/";

function head(pill, cls) {
  return html`<div class="card-head"><h2 class="t-label">QBQ price <span class="pc-src">internal market, BTC/QBQ</span></h2><span class="pill ${cls}">${pill}</span></div>`;
}
function fxLine(s) {
  return s.fx === "ok"
    ? html`<p class="pc-sub">\u2248 ${usd(s.usdPerQbq)} per QBQ <span class="muted">at ${usd(s.btcUsd)} per BTC</span></p>`
    : html`<p class="pc-sub"><span class="pill warn">USD conversion unavailable</span> <span class="muted">The BTC price above is still valid.</span></p>`;
}

function body(s, full) {
  const link = full ? "" : html`<a class="pc-link" href="${marketHref}">Open the market</a>`;
  if (s.state === "loading") {
    return html`${head("Checking", "")}<p class="pc-main"><span class="skel pc-skel">Loading</span></p><p class="pc-sub"><span class="skel pc-skel-s">Loading</span></p>`;
  }
  if (s.state === "sufficient") {
    const good = s.status === "reliable" || s.status === "moderate";
    return html`${head(good ? "Verified trades" : CONFIDENCE_LABEL[s.status] || "Low confidence", good ? "ok" : "warn")}
      <p class="pc-main figure"><span class="tnum">${fmtBTC(s.satPerQbq)}</span><span class="unit">BTC per QBQ</span></p>
      ${fxLine(s)}
      <dl class="pc-meta">
        <div><dt>Freshness</dt><dd>${s.ageSecs === null ? "\u2014" : "newest verified trade " + fmtDuration(s.ageSecs) + " ago"}</dd></div>
        <div><dt>Confidence</dt><dd>${CONFIDENCE_LABEL[s.status] || "\u2014"}${s.confidence === null ? "" : " \u00b7 " + s.confidence + " of 100"}</dd></div>
        ${full ? html`<div><dt>Basis</dt><dd>${s.verifiedTrades === null ? "verified trades" : fmtInt(s.verifiedTrades) + " verified trades"}</dd></div>` : ""}
      </dl>
      <p class="t-caption pc-note">A reference price from completed, verified BTC/QBQ swaps. It is not a quote and not a forecast.</p>${link}`;
  }
  if (s.state === "stale") {
    return html`${head("Stale", "warn")}
      <p class="pc-main figure is-stale"><span class="tnum">${fmtBTC(s.satPerQbq)}</span><span class="unit">BTC per QBQ</span></p>
      ${fxLine(s)}
      <dl class="pc-meta">
        <div><dt>Last verified trade</dt><dd>${s.priceTime ? utc(s.priceTime) + " (" + fmtDuration(s.ageSecs) + " ago)" : "time not reported"}</dd></div>
      </dl>
      <p class="t-caption pc-note"><b>Stale:</b> no verified trade is recent enough. This is the last reference price, shown with its time. It may not reflect the market now.</p>${link}`;
  }
  if (s.state === "bidask") {
    return html`${head("No reference price", "")}
      <p class="pc-main pc-words">No reference price</p>
      <dl class="pc-meta pc-book">
        <div><dt>Best bid</dt><dd class="tnum">${s.bestBid ? fmtBTC(s.bestBid) + " BTC" : "none"}</dd></div>
        <div><dt>Best ask</dt><dd class="tnum">${s.bestAsk ? fmtBTC(s.bestAsk) + " BTC" : "none"}</dd></div>
      </dl>
      <p class="t-caption pc-note">These are open offers: what someone asks or bids per QBQ. An offer is not a price. A reference price appears only after enough verified trades.</p>${link}`;
  }
  if (s.state === "forming") {
    const pre = s.reason === "prelaunch";
    const sub = s.detail === "insufficient"
      ? "Insufficient verified trades: " + fmtInt(s.verifiedTrades) + " so far."
      : "No verified trades yet.";
    const note = pre
      ? "Pre-launch: the network has not launched, so no trade can exist. A reference price appears only after enough verified BTC/QBQ swaps."
      : s.reason === "no_board"
        ? "The swap board is not available on the DNA that serves this site. A reference price appears only after enough verified BTC/QBQ swaps."
        : "A reference price appears only after enough verified BTC/QBQ swaps. Until then no number is shown.";
    return html`${head(pre ? "Pre-launch" : "Price forming", "info")}
      <p class="pc-main pc-words">Price forming</p>
      <p class="pc-sub">${sub}</p>
      <p class="t-caption pc-note">${note}</p>${link}`;
  }
  return html`${head("Unavailable", "")}
    <p class="pc-main pc-words">Market data unavailable</p>
    <p class="pc-sub">The market service did not answer.</p>
    <p class="t-caption pc-note">No price is shown rather than an old or invented one. This card updates by itself when data returns.</p>${link}`;
}

function draw() {
  document.querySelectorAll("[data-price-card]").forEach((card) => {
    card.setAttribute("data-state", current.state);
    setHTML(card, body(current, card.getAttribute("data-size") === "full"));
  });
  listeners.forEach((fn) => { try { fn(current); } catch (e) { /* a listener must not stop the card */ } });
}

async function load(first) {
  if (first) { current = { state: "loading" }; draw(); }
  const [market, fx] = await Promise.all([get("/v1/swap/market", { maxAge: 15000 }), get("/v1/btc-price", { maxAge: 60000 })]);
  // silence means "pre-launch" only while nothing has ever answered; after that it means the market is unavailable
  current = derivePrice(market, fx, { launched: whyUnavailable() === "no_answer" });
  draw();
}

load(true);
setInterval(() => { if (!document.hidden) load(false); }, POLL_MS);
// follow the header's status check at once when the DNA goes away or comes back
let up = null;
window.addEventListener("qbq-info", (e) => { const now = !!e.detail; if (up !== null && now !== up) load(false); up = now; });
