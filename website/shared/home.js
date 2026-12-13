/* The landing pages of both sites: the explorer's search box, the live DNA Map in the hero, the
   DNA count of the network strip, the latest blocks and transactions and the calculator teaser.

   Every block starts in the honest state the build wrote (pre-launch, or "Network data
   unavailable") and changes only when the DNA answers. The map in the hero is drawn at once;
   the latest lists are fetched when they come near the screen and then follow the heartbeat of
   site.js (a new block or a change of the mempool), merged in place. Pulses on the map run only
   on real events and never with effects off or reduced motion (pulsemap.js).

   The search box is a GET form to the explorer, which reads ?q= and classifies the text with
   its own search(); here the form is only submitted by navigation, so a cross-site search from
   qubiqoin.org is not subject to form-action, and the chosen theme travels along. */
import { config, get, listOf, whyUnavailable, html, raw, setHTML, fmtInt, fmtQBQ, qbq, fmtBytes, fmtHashrate, fmtPpm, ago, utc, shortHash, isHash, isAddress, isHeight, bareName, num } from "./api.js";
import { lastInfo, lastTip } from "./site.js";
import { estimate, toHashrate } from "./calc.js";
import { mapModel, mountPulseMap } from "./pulsemap.js";
import { morph } from "./morph.js";

const DASH = "\u2014";
const NETWORK = { mainnet: "Mainnet", testnet: "Testnet", devnet: "Devnet" };
const ICON = (name) => raw(`<svg class="ic" aria-hidden="true" focusable="false"><use href="/s/icons.svg${config.version ? "?v=" + encodeURIComponent(config.version) : ""}#i-${name}"/></svg>`);
const explorer = (config.site === "com" ? "" : (config.sites && config.sites.com) || "") + "/explorer/";

/* Runs fn once, when el comes within `margin` of the screen. */
function whenNear(el, margin, fn) {
  if (!el) return;
  if (!("IntersectionObserver" in window)) { fn(); return; }
  const io = new IntersectionObserver((entries) => {
    if (entries.some((e) => e.isIntersecting)) { io.disconnect(); fn(); }
  }, { rootMargin: margin + " 0px" });
  io.observe(el);
}

function theme() {
  try { const t = window.localStorage.getItem("qbq-theme"); return t === "dark" || t === "light" ? t : null; } catch (e) { return null; }
}

/* ------------------------------------------------------------------ search */
document.querySelectorAll("[data-find]").forEach((form) => {
  const input = form.querySelector("[data-find-input]");
  input.addEventListener("input", () => input.setCustomValidity(""));
  form.addEventListener("submit", (e) => {
    e.preventDefault();
    const q = input.value.trim().toLowerCase();
    if (!isHeight(q) && !isHash(q) && !isAddress(q) && !bareName(q)) {
      input.setCustomValidity("Enter a height, a 64-character hash or transaction ID, a QBQ address or a name such as alex.q.");
      input.reportValidity();
      return;
    }
    let url;
    try { url = new URL(form.getAttribute("action"), window.location.href); } catch (err) { return; }
    url.searchParams.set("q", q);
    if (url.origin !== window.location.origin && theme()) url.searchParams.set("theme", theme());
    window.location.assign(url.toString());
  });
});

const blockLink = document.querySelector("[data-find-block]");
if (blockLink) {
  const fallback = blockLink.href;
  const updateBlock = info => {
    const available = Number.isSafeInteger(info?.height) && info.height >= 0;
    blockLink.href = available ? explorer + "#/block/" + info.height : fallback;
    blockLink.querySelector("span").textContent = available ? "Latest block" : "Browse blocks";
    blockLink.querySelector("b").textContent = available ? "#" + fmtInt(info.height) : "";
  };
  window.addEventListener("qbq-info", event => updateBlock(event.detail));
  updateBlock(lastInfo());
}

/* ------------------------------------------------------------------ the DNA count of the strip */
const dnaCells = document.querySelectorAll('[data-net="dna"]');
async function dnaCount(info) {
  if (!dnaCells.length || !info) return;      // without /v1/info, site.js has already written the dash
  const r = await get("/v1/netmap", { maxAge: 60000 });
  const text = r.state === "ok" && Number.isSafeInteger(r.data.nodes_total) && r.data.nodes_total >= 0 ? fmtInt(r.data.nodes_total) : DASH;
  dnaCells.forEach((el) => { el.textContent = text; el.classList.remove("skel"); });
}
window.addEventListener("qbq-info", (e) => { dnaCount(e.detail); });
dnaCount(lastInfo());

/* ------------------------------------------------------------------ latest blocks and transactions */
function unavailable(what) {
  return html`<div class="state-box" role="status" data-state="unavailable"><h4 class="t-h3">Network data unavailable</h4><p>${whyUnavailable() === "no_answer"
    ? "The DNA that serves this site did not answer, so no " + what + " is shown rather than an old or invented one."
    : "Pre-launch: the network has not launched, so there is no " + what + " yet."}</p></div>`;
}
const count = (v) => (Array.isArray(v) ? v.length : Number.isSafeInteger(v) ? v : null);
const plural = (n, one, many) => fmtInt(n) + " " + (n === 1 ? one : many);

function blockList(blocks) {
  if (!blocks.length) return html`<p class="ex-empty">No blocks yet.</p>`;
  return html`<ul class="lt-list">${blocks.map((b) => {
    const txs = count(b.txs), shares = count(b.shares);
    const meta = [isHash(b.hash) ? shortHash(b.hash) : "", txs === null ? "" : plural(txs, "transaction", "transactions"), shares === null ? "" : plural(shares, "share", "shares")].filter(Boolean).join(" \u00b7 ");
    return html`<li><a class="lt-row" href="${explorer}#/block/${b.height}"><span class="lt-ic">${ICON("cube")}</span>
      <span class="lt-main"><b class="tnum">Block ${fmtInt(b.height)}</b><em class="mono">${meta}</em></span>
      <span class="lt-side"><b class="tnum">${Number.isSafeInteger(b.subsidy) ? qbq(b.subsidy) : DASH}</b><em data-noflash>${ago(b.time ?? b.timestamp)}</em></span></a></li>`;
  })}</ul>`;
}

function txList(rows) {
  if (!rows.length) return html`<p class="ex-empty">No transaction in the mempool or in the latest blocks.</p>`;
  return html`<ul class="lt-list">${rows.map((t) => html`<li><a class="lt-row" href="${explorer}#/tx/${t.txid}"><span class="lt-ic${t.height === undefined ? " wait" : ""}">${ICON(t.height === undefined ? "clock" : "swap")}</span>
    <span class="lt-main"><b class="mono">${shortHash(t.txid)}</b><em>${t.height === undefined ? "Waiting in the mempool" : "In block " + fmtInt(t.height)}${Number.isSafeInteger(t.size) ? " \u00b7 " + fmtBytes(t.size) : ""}</em></span>
    <span class="lt-side"><b class="tnum">${Number.isSafeInteger(t.fee) ? qbq(t.fee) : DASH}</b><em data-noflash>${t.height === undefined ? "fee, " + ago(t.time) : "fee"}</em></span></a></li>`)}</ul>`;
}

/* The first paint writes the list; later ones (after a new block or new waiting transactions)
   merge into it, so a new row slides in highlighted and the others stay where they are. */
function paintList(el, markup) {
  if (el && el.querySelector(".lt-list") && String(markup).includes('class="lt-list"')) morph(el, markup);
  else setHTML(el, markup);
}

const latest = document.querySelector("[data-home-latest]");
if (latest) {
  const blocksEl = latest.querySelector("[data-home-blocks]"), txsEl = latest.querySelector("[data-home-txs]"), whenEl = latest.querySelector("[data-latest-when]");
  let up = null, loading = false;
  const load = async (poolOnly) => {
    if (loading) return;
    loading = true;
    try { await paintLatest(poolOnly); } finally { loading = false; }
  };
  const paintLatest = async (poolOnly) => {
    // the block list is asked again only when the tip moved; a mempool change alone asks for the mempool
    const [b, m] = await Promise.all([get("/v1/blocks?limit=30", { maxAge: poolOnly ? 600000 : 4000 }), get("/v1/mempool")]);
    if (b.state !== "ok") {
      // a good list stays when a refresh fails; the header says the DNA is not answering
      if (up) return;
      up = false;
      setHTML(blocksEl, unavailable("block"));
      setHTML(txsEl, unavailable("transaction"));
      if (whenEl) whenEl.textContent = "";
      return;
    }
    up = true;
    const blocks = listOf(b.data, "blocks").items.filter((x) => Number.isSafeInteger(x.height) && x.height >= 0);
    paintList(blocksEl, blockList(blocks.slice(0, 6)));
    const rows = [];
    if (m.state === "ok") listOf(m.data, "txs").items.slice(0, 3).forEach((x) => { if (isHash(x.txid)) rows.push({ txid: x.txid, fee: x.fee, size: x.size, time: x.added }); });
    const withTxs = blocks.filter((x) => count(x.txs) > 0).slice(0, 3);
    const details = await Promise.all(withTxs.map((x) => get("/v1/block/" + x.height, { maxAge: 60000 })));
    details.forEach((d, i) => {
      if (d.state !== "ok") return;
      listOf(d.data, "txs").items.forEach((t) => { if (isHash(t.txid)) rows.push({ txid: t.txid, fee: t.fee, size: t.size, height: withTxs[i].height }); });
    });
    paintList(txsEl, txList(rows.slice(0, 6)));
    const info = lastInfo();
    if (whenEl) whenEl.textContent = "Updated " + utc(Date.now() / 1000).slice(11, 19) + " UTC" + (info && info.network && info.network !== "mainnet" ? " \u00b7 " + (NETWORK[info.network] || "Unknown network") + " data" : "");
  };
  whenNear(latest, "300px", () => {
    load(false);
    // the heartbeat of site.js: a new block, or a change of the mempool, refreshes the two lists
    window.addEventListener("qbq-live", (e) => {
      const c = e.detail && e.detail.change;
      if (c && !c.first && (c.tip || c.pool)) load(!c.tip);
    });
    window.addEventListener("qbq-info", (e) => { if (!!e.detail !== up) { if (!e.detail) up = null; load(false); } });
  });
}

/* ------------------------------------------------------------------ the live DNA Map in the hero */
/* On screen from the first moment, so it is drawn at once. The counts come from /v1/netmap (asked
   at most once a minute: the node takes one snapshot a minute), the pulses from the heartbeat of
   site.js, which sees each new block and each rise of the mempool. pulsemap.js says what is what. */
const pulseCard = document.querySelector("[data-pulse-map]");
if (pulseCard) {
  const why = () => (whyUnavailable() === "no_answer"
    ? "The seed DNA that serves this page did not answer, so no DNA and no line is drawn."
    : "The network has not launched, so there is no DNA to draw.");
  const pm = mountPulseMap(pulseCard, { compact: true, seed: config.seed || null, unavailableText: why() });
  pm.event(null, lastTip());      // the heartbeat may have answered before this module ran
  let busy = false;
  const loadMap = async () => {
    if (busy) return;
    busy = true;
    const m = await get("/v1/netmap", { maxAge: 60000 });
    busy = false;
    pm.update(mapModel(m.state === "ok" ? m.data : null, config.seed || null), why());
  };
  loadMap();
  window.addEventListener("qbq-live", (e) => {
    if (!e.detail) return;
    pm.event(e.detail.change, e.detail.tip);
    loadMap();          // a request only when the snapshot in the cache is older than a minute
  });
  window.addEventListener("qbq-info", (e) => { if (!e.detail && pm.model && pm.model.state !== "unavailable") loadMap(); });
}

/* ------------------------------------------------------------------ the calculator teaser */
const mini = document.getElementById("miniCalc");
if (mini) {
  const hashEl = document.getElementById("miniHash"), unitEl = document.getElementById("miniUnit");
  const outEl = document.getElementById("miniOut"), stateEl = document.getElementById("miniState");
  let info = lastInfo();
  const render = () => {
    const live = !!info && num(info.hashrate) > 0 && Number.isSafeInteger(info.height);
    if (stateEl) {
      stateEl.classList.remove("info", "ok");
      if (info) { stateEl.textContent = "Live: " + (NETWORK[info.network] || "unknown network"); stateEl.classList.add(info.network === "mainnet" ? "ok" : "info"); }
      else stateEl.textContent = whyUnavailable() === "no_answer" ? "Live data unavailable" : "Pre-launch: no live data";
    }
    const mine = toHashrate(hashEl.value, unitEl.value);
    if (!mine) {
      setHTML(outEl, html`<p class="calc-empty">Enter your hashrate to see the expected QBQ per day${live ? html` at the network's hashrate of <b>${fmtHashrate(info.hashrate)}</b>` : ""}.</p>`);
      return;
    }
    if (!live) {
      setHTML(outEl, html`<p class="calc-empty">${info ? "The DNA reports no network hashrate yet" : whyUnavailable() === "no_answer" ? "The live network hashrate is unavailable" : "There is no network hashrate before launch"}, so no estimate is shown. The full calculator takes a network hashrate that you type in.</p>`);
      return;
    }
    const subsidy = Number.isSafeInteger(info.subsidy) && info.subsidy >= 0 ? info.subsidy : undefined;
    const r = estimate({ hashrate: mine, networkHashrate: num(info.hashrate), height: info.height + 1, subsidy });
    const d = r.periods.day;
    if (!r.valid || !d) { setHTML(outEl, html`<p class="calc-empty">No estimate for this input.</p>`); return; }
    const share = r.sharePpm >= 1000 ? "About " + fmtPpm(r.sharePpm) : "Less than 0.1%";
    const source = info.network === "mainnet" ? "" : info.network === "devnet" || info.network === "testnet" ? ", from " + info.network + " data" : ", from an unknown network";
    setHTML(outEl, html`<div class="mini-kpi"><span>Expected per day</span><b class="tnum">${qbq(d.expected, { maxDecimals: 4 })}</b>
      <em>${Math.round(r.coverage * 100)}% range: ${fmtQBQ(d.low, { maxDecimals: 4 })} to ${qbq(d.high, { maxDecimals: 4 })}</em></div>
      <p class="t-caption">${share} of the work, with the network at ${fmtHashrate(info.hashrate)} and a subsidy of ${qbq(r.rewardPerBlock)} per block${source}. Fees are left out.</p>`);
  };
  hashEl.addEventListener("input", render);
  unitEl.addEventListener("change", render);
  window.addEventListener("qbq-info", (e) => { info = e.detail || null; render(); });
  render();
}
