/* /market/: the BTC/QBQ market and the Q-ID name market, as tabs.

   The price card (price.js) is the same component as on the landing pages. This file adds
   the lists under it. Before the swap board exists it shows the truthful empty state: no
   offers and no trades, and says why.

   Provisional shapes (the swap board is "specified with the swap module" in docs/spec/api.md):
     GET /v1/swap/offers -> { items: [{ side: "sell" | "buy", qbq (qubit), price (satoshi per QBQ), expires (unix) }] }
     GET /v1/swap/market -> { recent: [{ time, qbq (qubit), price (satoshi per QBQ), verified }] }
   Specified shapes: GET /v1/names/market, GET /v1/names/sales (archive). */
import { get, listOf, whyUnavailable, html, setHTML, fmtBTC, fmtInt, qbq, utc, ago, bareName, isHash, toBig } from "./api.js";

const gone = () => whyUnavailable() === "no_answer";

const DASH = "\u2014";
const offersEl = document.getElementById("mkOffers");
const tradesEl = document.getElementById("mkTrades");
const namesEl = document.getElementById("mkNames");
const salesEl = document.getElementById("mkSales");

function box(title, text) { return html`<div class="state-box" role="status"><h3 class="t-h3">${title}</h3><p>${text}</p></div>`; }
const loading = html`<div class="state-box" role="status" aria-busy="true"><span class="skel state-skel">Loading</span><span class="skel state-skel short">Loading</span></div>`;

function table(heads, rows) {
  return html`<div class="table-wrap"><table class="data"><thead><tr>${heads.map((h) => html`<th scope="col" class="${h.num ? "num" : ""}">${h.t}</th>`)}</tr></thead>
    <tbody>${rows.map((r) => html`<tr>${r.map((c, i) => html`<td data-label="${heads[i].t}" class="${heads[i].num ? "num" : ""}">${c}</td>`)}</tr>`)}</tbody></table></div>`;
}

function silent(r, what) {
  if (r.state === "not_found" || r.state === "unsupported") {
    return box("The swap board is not running yet", "The DNA that serves this site has no swap board, so there are no " + what + ". When the board exists, they appear here by themselves.");
  }
  return gone()
    ? box("Market data unavailable", "The market service did not answer. No " + what + " are shown rather than old ones.")
    : box("No " + what + " yet", "Pre-launch: the QUBIQOIN Network has not launched and the swap board does not exist yet. There is nothing to list.");
}

function total(qubit, price) {
  const q = toBig(qubit), p = toBig(price);
  return q === null || p === null ? DASH : fmtBTC(q * p / 100000000n) + " BTC";
}

async function loadSwap(first) {
  if (first) { setHTML(offersEl, loading); setHTML(tradesEl, loading); }
  const [offers, market] = await Promise.all([get("/v1/swap/offers", { maxAge: 15000 }), get("/v1/swap/market", { maxAge: 15000 })]);
  if (offers.state !== "ok") setHTML(offersEl, silent(offers, "offers"));
  else {
    const rows = listOf(offers.data, "offers").items.slice(0, 100).map((o) => [
      o.side === "sell" ? html`<span class="tag">sells QBQ</span>` : o.side === "buy" ? html`<span class="tag accent">buys QBQ</span>` : DASH,
      qbq(o.qbq), html`${fmtBTC(o.price)} BTC`, total(o.qbq, o.price), ago(o.expires) === DASH ? DASH : utc(o.expires),
    ]);
    setHTML(offersEl, rows.length
      ? table([{ t: "Offer" }, { t: "Amount", num: 1 }, { t: "Asked or bid per QBQ", num: 1 }, { t: "Total", num: 1 }, { t: "Expires" }], rows)
      : box("No open offers", "Nobody is offering to buy or sell QBQ on this board right now."));
  }
  if (market.state !== "ok") setHTML(tradesEl, silent(market, "verified trades"));
  else {
    const rows = listOf(market.data, "recent").items.slice(0, 50).map((x) => [
      utc(x.time), qbq(x.qbq), html`${fmtBTC(x.price)} BTC`, total(x.qbq, x.price),
      x.verified ? html`<span class="pill ok">Verified</span>` : html`<span class="pill">Reported, not verified</span>`,
    ]);
    setHTML(tradesEl, rows.length
      ? table([{ t: "Time" }, { t: "Amount", num: 1 }, { t: "Price per QBQ", num: 1 }, { t: "Total", num: 1 }, { t: "Check" }], rows)
      : box("No verified trades yet", "No BTC/QBQ swap has completed on this board. A reference price needs verified trades, so none is shown."));
  }
}

async function loadNames(first) {
  if (first) { setHTML(namesEl, loading); setHTML(salesEl, loading); }
  const [list, sales] = await Promise.all([get("/v1/names/market", { maxAge: 15000 }), get("/v1/names/sales?limit=50", { maxAge: 30000 })]);
  if (list.state !== "ok") {
    setHTML(namesEl, gone() || list.state === "not_found" || list.state === "unsupported"
      ? box("Name market unavailable", "The DNA that serves this site did not provide name listings.")
      : box("No listings yet", "Pre-launch: no Q-ID name exists yet. On mainnet, registration opens at block 1,440."));
  } else {
    const rows = listOf(list.data, "listings").items.slice(0, 100).map((x) => {
      const n = bareName(x.name);
      return [n ? html`<a href="/explorer/#/name/${n}">${n}.q</a>` : DASH,
        x.kind === "ask" ? html`<span class="tag">for sale</span>` : x.kind === "bid" ? html`<span class="tag accent">offer to buy</span>` : DASH,
        qbq(x.price), utc(x.expires)];
    });
    setHTML(namesEl, rows.length
      ? table([{ t: "Name" }, { t: "Listing" }, { t: "Price", num: 1 }, { t: "Expires" }], rows)
      : box("No listings", "This DNA has received no listing or offer for a Q-ID name. Listings are relayed between DNA; another DNA may know others."));
  }
  if (sales.state === "unsupported") {
    setHTML(salesEl, box("Archive index not available on this node", "Completed name sales are served by a DNA (full node) with the archive capability. This one does not keep that index."));
  } else if (sales.state !== "ok") {
    setHTML(salesEl, gone() ? box("Sales unavailable", "The DNA that serves this site did not answer.") : box("No sales yet", "Pre-launch: no name has been sold."));
  } else {
    const rows = listOf(sales.data, "sales").items.slice(0, 50).map((x) => {
      const n = bareName(x.name);
      return [n ? html`<a href="/explorer/#/name/${n}">${n}.q</a>` : DASH, qbq(x.price), html`<a href="/explorer/#/block/${Number.isSafeInteger(x.height) ? x.height : 0}">${fmtInt(x.height)}</a>`,
        isHash(x.txid) ? html`<a class="mono" href="/explorer/#/tx/${x.txid}">${x.txid.slice(0, 10)}\u2026</a>` : DASH];
    });
    setHTML(salesEl, rows.length
      ? table([{ t: "Name" }, { t: "Price paid", num: 1 }, { t: "Block", num: 1 }, { t: "Transaction" }], rows)
      : box("No sales recorded", "No confirmed transfer has paid a previous owner yet."));
  }
}

/* ---- tabs ---- */
const tabs = document.querySelectorAll("[data-tab]");
function select(id, focus) {
  tabs.forEach((b) => {
    const on = b.getAttribute("data-tab") === id;
    b.setAttribute("aria-selected", on ? "true" : "false");
    b.classList.toggle("on", on);
    b.tabIndex = on ? 0 : -1;
    const panel = document.getElementById(b.getAttribute("data-tab"));
    if (panel) panel.hidden = !on;
    if (on && focus) b.focus();
  });
}
tabs.forEach((b, i) => {
  b.addEventListener("click", () => { select(b.getAttribute("data-tab")); history.replaceState(null, "", "#" + b.getAttribute("data-tab")); });
  b.addEventListener("keydown", (e) => {
    if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
    const next = tabs[(i + (e.key === "ArrowRight" ? 1 : tabs.length - 1)) % tabs.length];
    select(next.getAttribute("data-tab"), true);
  });
});

if (offersEl) {
  select(location.hash === "#names" ? "names" : "btc");
  loadSwap(true);
  loadNames(true);
  setInterval(() => { if (!document.hidden) { loadSwap(false); loadNames(false); } }, 60000);
  // follow the header's status check at once when the DNA goes away or comes back
  let up = null;
  window.addEventListener("qbq-info", (e) => { const now = !!e.detail; if (up !== null && now !== up) { loadSwap(false); loadNames(false); } up = now; });
}
