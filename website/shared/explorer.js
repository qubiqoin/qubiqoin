/* The QUBIQOIN explorer: one page, hash-routed, on the REST API of docs/spec/api.md.

   QUBIQOIN is a transparent chain, so this explorer shows everything: inputs with the outputs
   they spend, values, addresses, name operations and DATA payloads.

   Routes: #/  #/blocks[/<before>]  #/block/<height|hash>  #/tx/<txid>  #/address/<address>
           #/name/<name>  #/richlist  #/distribution  #/miners[/<window>]  #/mining  #/dna  #/security

   Every view has every state: loading (bounded by the request timeout), not found, API
   unavailable, "archive index not available on this node" (HTTP 501), and "the answer could
   not be read": every view runs inside one guard, so an answer that is valid JSON but not what
   a view expects ends in that state instead of leaving the loading skeleton. List items that
   are not records are dropped by listOf, and every lookup in a table of this file by a key
   from the API goes through pick, which finds no inherited property.

   Safety: all markup is built with the html tag of api.js, which escapes every interpolated
   value. Names, DATA payloads and user agents are attacker-controlled text. Only values that
   pass a validator (hex, height, address, name) are ever put into a link or a request path.

   Live: the latest blocks, the newest page of the block list, a block, a transaction and an
   address follow the tip without a reload. site.js asks /v1/info every 15 s and sends a
   "qbq-live" event when the tip or the mempool changes; the view on screen then fetches again
   only what that can have changed (live.js: a waiting transaction on every block and mempool
   change, a deeply confirmed one every ten blocks, its count following the tip in between; an
   address's lists only when its summary changed) and merges the result into the page (morph.js),
   highlighting each value that changed. A failed refresh leaves the last answer on screen; the
   indicator next to the title says that the DNA is not answering. URLs and routes are unchanged.

   The shapes are those of docs/spec/api.md, which the node is tested against (and this page
   against a real node; see docs/evidence/website-live-node.md). By the number rule of that
   contract, `nonce`, `difficulty`, `work` and `share_difficulty` are decimal strings: they are
   formatted from the string and never pass through a float where a digit matters.
     /v1/info              mode, spender_index, public_api; block_time_avg may be null, over block_time_window intervals
     /v1/blocks            { blocks: [{ height, hash, time, difficulty, miner (address), txs, shares, size, fees, subsidy }], next }
     /v1/block/{id}        the header fields plus miner_address and in_main_chain (false: a block of an abandoned
                           branch, served by hash, without payouts, fees or pool_after)
     /v1/tx/{txid}         in_main_chain, time, spender_index; inputs carry `reward: true` for a spent mining reward;
                           outputs carry spent (known in every mode), spent_by, salt and commit_hash
     /v1/mempool           txs: [{ txid, fee, size, fee_per_kb, added, depth }]
     /v1/address/../txs    { txs: [{ height, block, time, txid, received, sent, kind: "tx" | "reward", confirmations }], next }
     /v1/name/{name}       state available | active | grace | expired | opening_soon, registrable, grace_end, updated_height
     /v1/name/../history   { name, history, next }
     /v1/stats             points are groups of blocks; shares, txs and fees are sums over the group
     /v1/health            status "ok" | "degraded" | "warning", with `reasons`, `thresholds` and seeds as counts
     /v1/peers             { count, inbound, outbound, peers }; latency_ms rounded up to 10 ms; peers empty in public mode
     /v1/netmap            geography "none" | "country"; countries are counts at country centres, never per DNA
   Consensus constants (signature sizes, maturity, payout interval) come from /s/spec.js, which
   build.py writes from the consensus specification. */
import {
  get, resume, listOf, pick, whyUnavailable, html, setHTML, isHash, isHex, isAddress, isHeight, isName, bareName, toBig, num,
  fmtInt, qbq, fmtBytes, fmtHashrate, fmtDifficulty, fmtDuration, fmtPpm, fmtLatency, ago, utc, shortHash, addressOf, hrpFor, dataText,
  nonceOfHeader, exactBig,
} from "./api.js";
import { issuedAt, nextHalvingHeight, HALVING_INTERVAL, TOTAL_ISSUANCE } from "./calc.js";
import { lineChart } from "./charts.js";
import { morph } from "./morph.js";
import { refreshOn, mustFetch, confirmationsAt } from "./live.js";
import SPEC from "./spec.js";

const view = document.getElementById("view");
const tabs = document.getElementById("exTabs");
const liveInd = document.querySelector ? document.querySelector("[data-live-ind]") : null;
let token = 0;
let network = null;
let archive = null;      // whether the DNA keeps the address and name indexes; null until /v1/info has answered
let spenderIndex = null; // whether the DNA knows which transaction spent an output
let liveToken = -1;      // the token of the refresh the heartbeat started, while it is the current one
let live = null;         // that refresh: { why: "tip" | "pool", reorg, height }
let tipHeight = null;    // the height of the tip at the last heartbeat
const fetchedAt = new Map();    // path -> tip height when it was last fetched
let txPending = false;   // the transaction on screen waits in the mempool, or is not known yet

/* ------------------------------------------------------------------ small parts */

const DASH = "\u2014";
const mono = (s) => html`<span class="mono">${s}</span>`;
const plural = (n, one, many) => (n === 1 ? one : many);
function linkBlock(id, text) {
  const ok = (typeof id === "number" && isHeight(id)) || (typeof id === "string" && (isHash(id) || isHeight(id)));
  return ok ? html`<a href="#/block/${id}">${text ?? (typeof id === "number" ? fmtInt(id) : shortHash(id))}</a>` : html`${text ?? DASH}`;
}
function linkTx(txid, text) { return isHash(txid) ? html`<a class="mono" href="#/tx/${txid}">${text ?? shortHash(txid)}</a>` : mono(text ?? DASH); }
function linkAddr(a, short) {
  if (!isAddress(a)) return a ? mono(String(a)) : html`${DASH}`;
  return html`<a class="mono addr" href="#/address/${a}" title="${a}">${short ? a.slice(0, 12) + "\u2026" + a.slice(-8) : a}</a>`;
}
function linkName(n) { const b = bareName(n); return b ? html`<a href="#/name/${b}">${b}.q</a>` : html`${String(n ?? DASH)}`; }
function commitmentAddr(hex) { const a = addressOf(hex, hrpFor(network)); return a ? linkAddr(a) : mono(isHex(hex) ? hex : DASH); }
/* Per network: mainnet values when the network is not known. */
function per(key) { const m = SPEC[key] || {}; return pick(m, network) ?? m.mainnet; }

/* Rows carry their label as a key, so a live update that adds a row (a transaction that was just
   confirmed gains "Confirmations") inserts that row instead of shifting every value below it. */
function kv(rows) {
  return html`<dl class="kv">${rows.filter(Boolean).map(([k, v]) => html`<div${typeof k === "string" ? html` data-key="kv:${k}"` : ""}><dt>${k}</dt><dd>${v}</dd></div>`)}</dl>`;
}
/* A relative time ("2 min ago") changes on every refresh; it is updated without the highlight. */
function agoText(t) { return html`<span class="ago" data-noflash>${ago(t)}</span>`; }
function card(title, body, extra) {
  return html`<section class="glass ex-card"><div class="card-head"><h3 class="t-h3">${title}</h3>${extra || ""}</div>${body}</section>`;
}
function table(heads, rows, empty) {
  if (!rows.length) return html`<p class="ex-empty">${empty}</p>`;
  return html`<div class="table-wrap"><table class="data"><thead><tr>${heads.map((h) => html`<th scope="col" class="${h.num ? "num" : ""}">${h.t}</th>`)}</tr></thead>
    <tbody>${rows.map((r) => html`<tr>${r.map((c, i) => html`<td data-label="${heads[i].t}" class="${heads[i].num ? "num" : ""}">${c}</td>`)}</tr>`)}</tbody></table></div>`;
}
function stat(label, value, sub) { return html`<div class="ex-stat"><span>${label}</span><b class="tnum">${value}</b>${sub ? html`<em>${sub}</em>` : ""}</div>`; }

/* A network other than mainnet is named next to every heading: test coins are not QBQ of value. */
function netTag() {
  return network && network !== "mainnet" ? html` <span class="pill info ex-net">${network === "testnet" ? "Testnet" : network === "devnet" ? "Devnet" : "Unknown network"} data</span>` : "";
}
function heading(title, sub) {
  return html`<div class="ex-head"><h2 class="t-h2" tabindex="-1" id="exTitle">${title}${netTag()}</h2>${sub ? html`<p class="t-small">${sub}</p>` : ""}</div>`;
}

/* The four states that are not data. */
function stateBox(kind, what) {
  if (kind === "loading") {
    return html`<div class="state-box" role="status" aria-busy="true"><span class="skel state-skel">Loading</span><span class="skel state-skel short">Loading</span><span class="sr-only">Loading ${what}</span></div>`;
  }
  if (kind === "not_found") {
    return html`<div class="state-box" role="status" data-state="not_found"><h3 class="t-h3">Not found</h3><p>No ${what} with that identifier is known to this DNA. Check the value, or search again.</p></div>`;
  }
  if (kind === "unsupported") {
    return html`<div class="state-box" role="status" data-state="unsupported"><h3 class="t-h3">Archive index not available on this node</h3>
      <p>The DNA that serves this explorer does not keep the index this view needs (${what}). A DNA (full node) with the <code>archive</code> capability serves it. Blocks, transactions and name lookups still work here.</p></div>`;
  }
  if (kind === "invalid") {
    return html`<div class="state-box" role="status" data-state="invalid"><h3 class="t-h3">Not a valid request</h3><p>The DNA refused this ${what}. Check the value and search again.</p></div>`;
  }
  if (kind === "unreadable") {
    return html`<div class="state-box" role="status" data-state="unreadable"><h3 class="t-h3">The answer could not be read</h3>
      <p>The DNA that serves this explorer answered with data this page cannot read for ${what}. Nothing is shown rather than something wrong.</p>
      <p><button class="btn btn-sm" type="button" data-act="retry">Try again</button></p></div>`;
  }
  return html`<div class="state-box" role="status" data-state="unavailable"><h3 class="t-h3">Network data unavailable</h3>
    <p>${whyUnavailable() === "prelaunch"
      ? "Pre-launch: the QUBIQOIN Network has not launched, so there are no blocks, transactions or addresses to show yet."
      : "The DNA that serves this explorer did not answer. Nothing is shown rather than old or invented data."}</p>
    <p><button class="btn btn-sm" type="button" data-act="retry">Try again</button></p></div>`;
}
function failure(result, what) {
  if (result.state === "unavailable" && result.reason === "busy") {
    return html`<div class="state-box" role="status" data-state="unavailable"><h3 class="t-h3">The DNA is busy</h3>
      <p>The DNA that serves this explorer answered that it has too many requests right now. Nothing is shown rather than old data.</p>
      <p><button class="btn btn-sm" type="button" data-act="retry">Try again</button></p></div>`;
  }
  return stateBox(result.state === "ok" ? "unavailable" : result.state, what);
}

/* A live refresh (liveToken === token) merges the new markup into the view and highlights what
   changed. It never replaces a good view with a loading skeleton or with "unavailable": the
   indicator says when the DNA does not answer, and the last answer stays on screen. */
function show(markup, title) {
  const quiet = liveToken === token;
  if (quiet) {
    const s = String(markup);
    if (s.includes('aria-busy="true"') || s.includes('data-state="unavailable"') || s.includes('data-state="unreadable"')) return;
    morph(view, markup);
  } else setHTML(view, markup);
  document.title = (title ? title + " | " : "") + "QBQ Explorer";
}

function learn(info) {
  if (typeof info.network === "string") network = info.network;
  if (typeof info.mode === "string") archive = info.mode === "archive";
  else if (Array.isArray(info.capabilities)) archive = info.capabilities.includes("archive");
  if (typeof info.spender_index === "boolean") spenderIndex = info.spender_index;
}

/* The average block time and what it is over. Below two intervals the node sends null, and so
   does this page: there is nothing to average yet. */
export function blockTime(avg, window) {
  const n = Number.isSafeInteger(window) && window > 0 ? window : null;
  if (!(num(avg) > 0)) return { value: DASH, sub: "not enough blocks yet" };
  return { value: fmtDuration(avg), sub: n === null ? "recent blocks" : "last " + fmtInt(n) + " " + plural(n, "interval", "intervals") };
}
/* GET for a view. In a live refresh the answer comes from the DNA again, unless `reuse` says the
   cached one is still right (then nothing is requested). The tip height of each fetch is kept, so a
   deep confirmation count can follow the tip without asking. */
const lastData = new Map();
async function fetchFor(path, reuse) {
  const quiet = liveToken === token && live !== null;
  const r = await get(path, quiet ? { maxAge: reuse ? Infinity : 0 } : {});
  if (r.state === "ok") {
    if (!(quiet && reuse) && tipHeight !== null) fetchedAt.set(path, tipHeight);
    lastData.set(path, r.data);
  }
  return r;
}
/* Whether the cached answer for a confirmed transaction or block may be reused in this live refresh. */
function canReuse(path, confirmed, height) {
  const old = lastData.get(path);
  if (!(liveToken === token && live !== null) || !old || tipHeight === null) return false;
  return !mustFetch({ confirmed, confirmations: confirmationsAt(old.confirmations, height, tipHeight), fetchedAt: fetchedAt.get(path), height: tipHeight, reorg: live.reorg });
}
const confs = (given, height) => confirmationsAt(Number.isSafeInteger(given) ? given : null, Number.isSafeInteger(height) ? height : null, tipHeight);

async function knowNetwork() {
  if (network && archive !== null) return network;
  const r = await get("/v1/info", { maxAge: 10000 });
  if (r.state === "ok") learn(r.data);
  return network;
}

/* ------------------------------------------------------------------ home and the block list */

const BLOCK_HEADS = [{ t: "Height" }, { t: "Hash" }, { t: "Age" }, { t: "Header found by" }, { t: "Transactions", num: 1 }, { t: "Shares", num: 1 }, { t: "Fees", num: 1 }, { t: "Size", num: 1 }];
function blockTable(items, empty) {
  const rows = items.map((b) => [
    linkBlock(b.height), linkBlock(b.hash), agoText(b.time ?? b.timestamp), linkAddr(b.miner, true),
    fmtInt(Array.isArray(b.txs) ? b.txs.length : b.txs), fmtInt(b.shares), qbq(b.fees), fmtBytes(b.size),
  ]);
  return html`<div class="ex-blocks">${table(BLOCK_HEADS, rows, empty)}</div>`;
}

/* A header identifies its finder. The shares included in that block can belong to
   many other addresses, so never attribute the share count or subsidy to the finder.
   Use the same response for the ranking and the latest blocks, even during a reorg. */
const MINER_WINDOWS = [25, 100, 200];
const OVERVIEW_BLOCKS = 100;
const leadersPath = (n) => "/v1/blocks?limit=" + n;

export function rankMiners(blocks, limit = 200) {
  if (!Array.isArray(blocks) || blocks.length > limit) return null;
  const miners = new Map();
  let total = 0, previous = null;
  for (const b of blocks) {
    // A gap, duplicate or missing finder would skew percentages. Show no ranking
    // for an incomplete response. The genesis block has no miner.
    if (!Number.isSafeInteger(b?.height) || b.height < 0 || (previous !== null && previous - 1 !== b.height)) return null;
    previous = b.height;
    if (b.height === 0) continue;
    if (!isAddress(b.miner)) return null;
    if (!miners.has(b.miner)) miners.set(b.miner, { address: b.miner, count: 0, height: b.height, time: b.time ?? b.timestamp });
    miners.get(b.miner).count++;
    total++;
  }
  const rows = Array.from(miners.values()).sort((a, b) => b.count - a.count || b.height - a.height);
  return { rows, total };
}

/* Five coloured arcs for the five table rows, with the rest of the circle
   representing all other addresses. The table carries the numeric values. */
function minerRing({ rows, total }) {
  let angle = -Math.PI / 2;
  const point = (a) => (100 + 82 * Math.cos(a)).toFixed(3) + " " + (100 + 82 * Math.sin(a)).toFixed(3);
  const arcs = rows.slice(0, 5).map(({ count }, index) => {
    if (count === total) return html`<circle class="ex-tone-1" cx="100" cy="100" r="82"/>`;
    const start = angle;
    angle += 2 * Math.PI * count / total;
    const gap = Math.min(0.014, (angle - start) * 0.16);
    return html`<path class="ex-tone-${index + 1}" d="M${point(start + gap)} A82 82 0 ${angle - start - 2 * gap > Math.PI ? 1 : 0} 1 ${point(angle - gap)}"/>`;
  });
  return html`<div class="ex-ring">
    <svg viewBox="0 0 200 200" aria-hidden="true"><circle class="ex-ticks" cx="100" cy="100" r="97"/>
      <circle class="ex-rest" cx="100" cy="100" r="82"/>${arcs}</svg>
    <div><b>${fmtInt(rows.length)}</b><span>${plural(rows.length, "address", "addresses")}</span></div>
  </div>`;
}

function minerBoard(data, limit, full = false) {
  const blocks = Array.isArray(data) ? data : data.blocks ?? data.items;
  const ranking = rankMiners(blocks, limit);
  if (!ranking) return html`<div class="state-box" role="status"><h3 class="t-h3">Top miners unavailable</h3>
    <p>The node returned an incomplete block list.</p><button class="btn btn-sm" type="button" data-act="retry">Try again</button></div>`;
  const { rows, total } = ranking;
  if (!total) return html`<p class="ex-empty">Miner rankings start with the first block after genesis.</p>`;
  const percent = (count) => (count * 100 / total).toLocaleString("en-US", { maximumFractionDigits: 1 }) + "%";
  const leaders = rows.slice(0, 5);
  const rest = total - leaders.reduce((sum, r) => sum + r.count, 0);
  const ranked = (full ? rows : leaders).map((r, index) => html`<tr>
    <td><span class="ex-rank ex-tone-${index < 5 ? index + 1 : "other"}">${index + 1}</span></td>
    <td>${linkAddr(r.address, true)}</td>
    <td>${fmtInt(r.count)}<span class="ex-mobile"> ${plural(r.count, "block", "blocks")}</span></td>
    <td><svg class="ex-bar" aria-hidden="true" viewBox="0 0 100 4"><path d="M0 2 H${r.count * 100 / total}"/></svg><span>${percent(r.count)}</span></td>
    <td>${linkBlock(r.height, "#" + fmtInt(r.height))} <span title="${utc(r.time)}">${agoText(r.time)}</span></td>
  </tr>`);
  return html`<section class="ex-miners glass" aria-labelledby="miner-title">
    <div class="ex-miner-head">
      <h2 id="miner-title">${full ? "Mining addresses" : "Top miners"}</h2>
      <span>Last ${fmtInt(total)} ${plural(total, "block", "blocks")}</span>
      ${full ? "" : html`<a href="#/miners">View all <span aria-hidden="true">→</span></a>`}
    </div>
    <div class="ex-leaders">
      <div class="ex-breakdown">${minerRing(ranking)}
        ${rest ? html`<p>Other addresses <b>${percent(rest)}</b></p>` : ""}
      </div>
      <table class="ex-ranks" aria-label="Miners by number of blocks found">
        <thead><tr><th scope="col">Rank</th><th scope="col">Payout address</th><th scope="col">Blocks</th><th scope="col">Block share</th><th scope="col">Last seen</th></tr></thead>
        <tbody>${ranked}</tbody>
      </table>
    </div>
    <p class="ex-rule">Block share measures how often each address found a block. Rewards depend on credited shares. <a href="#/mining">Mining statistics</a></p>
  </section>`;
}

async function miners(arg, t) {
  const windowSize = MINER_WINDOWS.find((n) => String(n) === arg) ?? OVERVIEW_BLOCKS;
  const head = () => html`<div class="ex-window">${heading("Top miners")}<nav aria-label="Number of recent blocks">
    ${MINER_WINDOWS.map((n) => html`<a href="#/miners/${n}" ${n === windowSize ? html`aria-current="page"` : ""}>${n} blocks</a>`)}
  </nav></div>`;
  show(html`${head()}${stateBox("loading", "miner rankings")}`, "Top miners");
  const [info, result] = await Promise.all([get("/v1/info"), fetchFor(leadersPath(windowSize), false)]);
  if (t !== token) return;
  if (info.state !== "ok") { show(html`${head()}${failure(info, "chain data")}`, "Top miners"); return; }
  learn(info.data);
  show(html`${head()}${result.state === "ok" ? minerBoard(result.data, windowSize, true) : failure(result, "miner rankings")}`, "Top miners");
}

async function home(t) {
  show(html`${stateBox("loading", "network overview")}`, "");
  // only the mempool changed: the block list is still the one on screen
  const poolOnly = liveToken === t && live !== null && live.why === "pool";
  const [info, blocks, pool] = await Promise.all([get("/v1/info"), fetchFor(leadersPath(OVERVIEW_BLOCKS), poolOnly), fetchFor("/v1/mempool", false)]);
  if (t !== token) return;
  if (info.state !== "ok") { show(html`${heading("Latest blocks")}${failure(info, "chain data")}`, ""); return; }
  const i = info.data;
  learn(i);
  const bt = blockTime(i.block_time_avg, i.block_time_window);
  const stats = html`<div class="ex-stats ex-primary glass">
    ${stat("Block height", linkBlock(i.height), html`${network === "mainnet" ? "Mainnet" : netTag()}${i.synced === false ? " · Node syncing" : ""}`)}
    ${stat("Network hashrate", fmtHashrate(i.hashrate), "Estimated from shares")}
    ${stat("Average block time", bt.value, bt.sub)}
    ${stat("Block subsidy", qbq(i.subsidy), "Added to the reward pool")}
  </div>`;
  const details = html`<div class="ex-stats glass">
    ${stat("Difficulty", fmtDifficulty(i.difficulty))}
    ${stat("Issued", qbq(i.issued, { maxDecimals: 0 }), "of 21,000,000 nominal")}
    ${stat("Reward pool", qbq(i.pool, { maxDecimals: 2 }), "not yet credited")}
    ${stat("Mempool", i.mempool ? fmtInt(i.mempool.count) + " tx" : DASH, i.mempool ? fmtBytes(i.mempool.bytes) : "")}
  </div>`;
  const items = blocks.state === "ok" ? listOf(blocks.data, "blocks").items : [];
  const blocksCard = blocks.state === "ok"
    ? html`${minerBoard(blocks.data, OVERVIEW_BLOCKS)}${card("Latest blocks", blockTable(items.slice(0, 15), "No blocks yet."), html`<a class="btn btn-sm" href="#/blocks">All blocks</a>`)}`
    : failure(blocks, "block list");
  let mem = failure(pool, "mempool");
  if (pool.state === "ok") {
    const txs = listOf(pool.data, "txs").items.slice(0, 10).map((x) => [linkTx(x.txid), qbq(x.fee), fmtBytes(x.size),
      Number.isSafeInteger(x.fee_per_kb) ? fmtInt(x.fee_per_kb) + " qubit" : DASH, agoText(x.added)]);
    mem = html`${kv([["Waiting transactions", fmtInt(pool.data.count)], ["Total size", fmtBytes(pool.data.bytes)]])}
      ${table([{ t: "Transaction" }, { t: "Fee", num: 1 }, { t: "Size", num: 1 }, { t: "Fee per 1,000 bytes", num: 1 }, { t: "Received" }], txs, "The mempool is empty: no transaction is waiting.")}`;
  }
  show(html`<h2 class="sr-only" id="exTitle">Network overview</h2>
    ${stats}${blocksCard}${details}${card("Mempool", mem, html`<span class="t-caption">Highest fee rate first</span>`)}`, "");
}

async function blocks(before, t) {
  const from = isHeight(before) && Number(before) > 0 ? Number(before) : null;
  const head = heading("Blocks", "Every block of the main chain, newest first.");
  show(html`${head}${stateBox("loading", "the block list")}`, "Blocks");
  await knowNetwork();
  const r = await fetchFor("/v1/blocks?limit=50" + (from === null ? "" : "&before=" + from), false);
  if (t !== token) return;
  if (r.state !== "ok") { show(html`${head}${failure(r, "block list")}`, "Blocks"); return; }
  const list = listOf(r.data, "blocks");
  const first = list.items.length && Number.isSafeInteger(list.items[0].height) ? list.items[0].height : null;
  const pager = html`<nav class="ex-pager" aria-label="Pages of the block list">
    ${from !== null ? html`<a class="btn btn-sm" href="#/blocks${first !== null && first + 51 <= 1e12 ? "/" + (first + 51) : ""}">Newer blocks</a>` : ""}
    ${from !== null ? html`<a class="btn btn-sm" href="#/blocks">Newest</a>` : ""}
    ${list.next !== null ? html`<a class="btn btn-sm" href="#/blocks/${list.next}">Older blocks</a>` : ""}</nav>`;
  show(html`${head}${card(first === null ? "Blocks" : html`Blocks ${fmtInt(list.items[list.items.length - 1].height)} to ${fmtInt(first)}`,
    blockTable(list.items, "No blocks in this range."))}${pager}`, "Blocks");
}

/* ------------------------------------------------------------------ block */

async function block(id, t) {
  if (!(isHeight(id) || isHash(id))) { show(html`${heading("Block")}${stateBox("invalid", "block identifier")}`, "Block"); return; }
  show(html`${heading("Block")}${stateBox("loading", "the block")}`, "Block");
  await knowNetwork();
  const path = "/v1/block/" + id, old = lastData.get(path);
  const r = await fetchFor(path, !!old && old.in_main_chain === true && canReuse(path, true, old.height));
  if (t !== token) return;
  if (r.state !== "ok") { show(html`${heading("Block")}${failure(r, "block")}`, "Block"); return; }
  const b = r.data;
  const h = Number.isSafeInteger(b.height) ? b.height : null;
  // in_main_chain is the node's word; an answer without it falls back to the confirmations
  const main = typeof b.in_main_chain === "boolean" ? b.in_main_chain : num(b.confirmations) > 0;
  // on the main chain the count follows the tip between fetches
  const conf = main ? confs(b.confirmations, h) : b.confirmations;
  // the exact nonce: the decimal string of the API, else (an older node's JSON number) the raw header of a main-chain block
  let nonce = exactBig(b.nonce);
  if (nonce === null && h !== null && main) {
    const raw = await get("/v1/headers?from=" + h + "&count=1", { maxAge: 600000 });
    if (t !== token) return;
    const hex = raw.state === "ok" && Array.isArray(raw.data.headers) && (!isHash(raw.data.first_hash) || raw.data.first_hash === b.hash) ? raw.data.headers[0] : null;
    nonce = nonceOfHeader(hex);
  }
  const payouts = listOf(b.payouts).items.map((p) => [fmtInt(p.index), linkAddr(p.address), qbq(p.value), mono(outpointText(p.outpoint))]);
  const txs = listOf(b.txs).items.map((x) => [linkTx(x.txid), fmtInt(Array.isArray(x.inputs) ? x.inputs.length : x.inputs), fmtInt(Array.isArray(x.outputs) ? x.outputs.length : x.outputs), qbq(x.fee), fmtBytes(x.size)]);
  const nav = html`<nav class="ex-pager" aria-label="Neighbouring blocks">
    ${h !== null && h > 0 ? html`<a class="btn btn-sm" href="#/block/${h - 1}">${main ? "Previous block" : "Main-chain block at the previous height"}</a>` : ""}
    ${h !== null && main && num(conf) > 1 ? html`<a class="btn btn-sm" href="#/block/${h + 1}">Next block</a>` : ""}
    ${h !== null && !main ? html`<a class="btn btn-sm" href="#/block/${h}">Main-chain block at this height</a>` : ""}</nav>`;
  const maturity = per("maturity");
  const side = main ? "" : html`<div class="notice bad" role="status" data-side-branch><div><b>Not on the main chain.</b>
    This block belongs to a branch the network abandoned, or has not adopted. Its transactions are not confirmed by it, it created no payouts,
    and the main chain has another block at height ${fmtInt(b.height)}.</div></div>`;
  const neverMain = (v) => (v === null ? html`<span class="muted">not known: the block was never on the main chain</span>` : qbq(v));
  show(html`${heading(html`Block ${h === null ? "" : fmtInt(h)}${main ? "" : html` <span class="pill bad">Side branch</span>`}`)}
    ${side}
    ${card("Header", kv([
      ["Hash", mono(isHash(b.hash) ? b.hash : DASH)],
      ["Height", fmtInt(b.height)],
      ["Time", html`${utc(b.timestamp)} <span class="muted" data-noflash>(${ago(b.timestamp)})</span>`],
      ["In the main chain", main ? html`<span class="pill ok">Yes</span>` : html`<span class="pill bad">No</span> <span class="muted">a block of a side branch</span>`],
      ["Confirmations", main ? fmtInt(conf) : html`0 <span class="muted">this block is not on the main chain</span>`],
      ["Previous block", isHash(b.prev) ? html`<a class="mono" href="#/block/${b.prev}">${b.prev}</a>` : DASH],
      ["Header found by", isAddress(b.miner_address) ? linkAddr(b.miner_address) : commitmentAddr(b.miner)],
      ["Difficulty", fmtDifficulty(b.difficulty)],
      ["Nonce", nonce === null ? html`<span class="muted">not available as an exact number</span>` : mono(nonce.toString())],
      exactBig(b.work) !== null ? ["Chain work up to this block", mono(fmtInt(exactBig(b.work)))] : null,
      ["Version", fmtInt(b.version)],
      ["Size", html`${fmtBytes(b.size)} <span class="muted">(${fmtInt(b.size)} bytes)</span>`],
      ["Transaction root", mono(isHash(b.tx_root) ? b.tx_root : DASH)],
      ["Witness root", mono(isHash(b.witness_root) ? b.witness_root : DASH)],
      ["Share root", mono(isHash(b.share_root) ? b.share_root : DASH)],
      ["Header MMR root", mono(isHash(b.mmr_root) ? b.mmr_root : DASH)],
      ["Filter hash", mono(isHash(b.filter_hash) ? b.filter_hash : DASH)],
      ["Payout digest", mono(isHash(b.payout_digest) ? b.payout_digest : DASH)],
    ]))}
    ${card("Rewards", kv([
      ["Subsidy", qbq(b.subsidy)], ["Fees", neverMain(b.fees)], ["Reward pool after this block", neverMain(b.pool_after)],
      ["Shares credited", html`${fmtInt(b.shares)} <span class="muted">besides the block's own header; a share may be recorded up to ${fmtInt(SPEC.share_window)} blocks after it was mined</span>`],
      ["Distinct share miners", fmtInt(b.share_miners)],
    ]))}
    ${card("Payouts", table([{ t: "Index", num: 1 }, { t: "Address" }, { t: "Value", num: 1 }, { t: "Reward outpoint" }], payouts,
      main ? "This block paid no account. Payouts are made when accounts become eligible." : "None: payouts are known only for blocks of the main chain."),
      html`<span class="t-caption">reward outputs created by consensus, not transactions; spendable ${fmtInt(maturity)} ${plural(maturity, "block", "blocks")} later</span>`)}
    ${card("Transactions", table([{ t: "Transaction" }, { t: "Inputs", num: 1 }, { t: "Outputs", num: 1 }, { t: "Fee", num: 1 }, { t: "Size", num: 1 }], txs, "This block carries no transactions."))}
    ${nav}`, h === null ? "Block" : "Block " + fmtInt(h));
}

function outpointText(o) {
  if (typeof o === "string") return /^[0-9a-f]{64}:\d{1,10}$/.test(o) ? o.slice(0, 10) + "\u2026" + o.slice(56) : DASH;
  if (o && isHash(o.txid) && Number.isSafeInteger(o.index)) return shortHash(o.txid) + ":" + o.index;
  return DASH;
}

/* ------------------------------------------------------------------ transaction */

const KIND = { pay: "Payment", data: "Data", name_commit: "Name commitment", name: "Name", reward: "Mining reward" };
const OP = { register: "register", update: "update", renew: "renew", 0: "register", 1: "update", 2: "renew" };

function dataCell(hex) {
  if (!isHex(hex)) return html`<span class="muted">empty</span>`;
  const text = dataText(hex);
  return html`<div class="data-payload"><span class="t-caption">hex</span><code class="mono">${hex}</code>
    <span class="t-caption">text</span>${text === null ? html`<span class="muted">not printable text</span>` : html`<code class="mono">${text}</code>`}</div>`;
}

/* Both signatures of every participant authorization have a fixed size in consensus, so the
   bytes they take in a transaction follow exactly from the number of signers the node reports. */
function signatureCard(signers, size) {
  const n = BigInt(signers);
  const row = (bytes) => html`${fmtInt(signers)} \u00d7 ${fmtInt(bytes)} bytes = <b class="tnum">${fmtInt(n * BigInt(bytes))} bytes</b>`;
  const all = n * BigInt(SPEC.auth_bytes);
  const part = Number.isSafeInteger(size) && size > 0 ? fmtPpm(all * 1000000n / BigInt(size)) : null;
  return card("Signatures", html`${kv([
    ["Participant authorizations", html`${fmtInt(signers)}<br><span class="t-caption">Each signer adds one key bundle and two signatures over the same message. Both signatures must verify.</span>`],
    ["ML-DSA-87 signatures (FIPS 204)", row(SPEC.ml_sig_bytes)],
    ["SLH-DSA-SHAKE-256s signatures (FIPS 205)", row(SPEC.slh_sig_bytes)],
    ["Key bundles (both public keys)", row(SPEC.key_bundle_bytes)],
    ["Authorizations in total", html`<b class="tnum">${fmtInt(all)} bytes</b>${part ? html` <span class="muted">${part} of this transaction</span>` : ""}`],
  ])}<p class="t-caption">The sizes are fixed by the consensus specification: ${fmtInt(SPEC.auth_bytes)} bytes for each authorization, of which ${fmtInt(SPEC.ml_sig_bytes)} are the ML-DSA-87 signature and ${fmtInt(SPEC.slh_sig_bytes)} the SLH-DSA-SHAKE-256s signature.</p>`);
}

/* Whether outputs are still unspent, for an answer without the `spent` field (a node from before
   it): GET /v1/utxo answers for every unspent output in every mode. */
async function unspentMap(txid, outs) {
  const ask = outs.filter((o) => o.kind !== "data" && typeof o.spent !== "boolean" && !isHash(o.spent_by) && Number.isSafeInteger(o.index)).slice(0, 16);
  const results = await Promise.all(ask.map((o) => get("/v1/utxo/" + txid + "/" + o.index)));
  const m = new Map();
  ask.forEach((o, i) => { if (results[i].state === "ok") m.set(o.index, true); else if (results[i].state === "not_found") m.set(o.index, false); });
  return m;
}

async function tx(id, t) {
  if (!isHash(id)) { show(html`${heading("Transaction")}${stateBox("invalid", "transaction id")}`, "Transaction"); return; }
  show(html`${heading("Transaction")}${stateBox("loading", "the transaction")}`, "Transaction");
  await knowNetwork();
  const path = "/v1/tx/" + id, old = lastData.get(path);
  const r = await fetchFor(path, !!old && old.status === "confirmed" && old.in_main_chain !== false && canReuse(path, true, old.height));
  if (t !== token) return;
  // waiting or not (yet) known: the page also looks again when the mempool changes
  txPending = r.state === "not_found" || (r.state === "ok" && r.data.status !== "confirmed");
  if (r.state !== "ok") {
    show(html`${heading("Transaction")}${failure(r, "transaction")}${r.state === "not_found"
      ? html`<p class="t-caption">A transaction that is only in a block of an abandoned branch is not found either, until it is back in the mempool.</p>` : ""}`, "Transaction");
    return;
  }
  const x = r.data;
  const ins = listOf(x.inputs).items, outs = listOf(x.outputs).items;
  const confirmed = x.status === "confirmed";
  // the contract says in_main_chain is true exactly when confirmed; an answer that says otherwise is shown as it is, not trusted
  const offMain = confirmed && x.in_main_chain === false;
  const indexed = typeof x.spender_index === "boolean" ? x.spender_index : spenderIndex;
  const known = confirmed && outs.some((o) => o.kind !== "data" && typeof o.spent !== "boolean") && archive === false ? await unspentMap(id, outs) : null;
  if (t !== token) return;
  let sumIn = 0n, sumOut = 0n, exact = true, signers = 0;
  ins.forEach((i) => { const v = toBig(i.value); if (v === null) exact = false; else sumIn += v; if (Number.isSafeInteger(i.signers) && i.signers > 0) signers += i.signers; });
  outs.forEach((o) => { if (o.kind === "data") return; const v = toBig(o.value); if (v === null) exact = false; else sumOut += v; });
  const fee = toBig(x.fee);
  const bytes = Number.isSafeInteger(x.size) && x.size > 0 ? BigInt(x.size) : null;     // a size that is not a positive integer has no rate
  const rate = fee !== null && bytes !== null ? fmtInt(fee * 1000n / bytes) + " qubit per 1,000 bytes" : DASH;
  const inRows = ins.map((i, n) => [
    fmtInt(n),
    i.reward === true ? html`${mono(outpointText(i))} <span class="tag">reward output</span>` : isHash(i.txid) ? html`<a class="mono" href="#/tx/${i.txid}">${shortHash(i.txid)}:${fmtInt(i.index)}</a>` : DASH,
    linkAddr(i.address, true), i.reward === true ? KIND.reward : pick(KIND, i.kind) || String(i.kind ?? DASH), qbq(i.value),
    html`branch ${fmtInt(i.branch)}, ${fmtInt(i.signers)} ${plural(i.signers, "signer", "signers")}${Number.isSafeInteger(i.signers) && i.signers > 0
      ? html`<br><span class="t-caption">${fmtInt(i.signers * SPEC.ml_sig_bytes)} + ${fmtInt(i.signers * SPEC.slh_sig_bytes)} bytes of signatures</span>` : ""}`,
  ]);
  const outRows = outs.map((o) => {
    const kind = pick(KIND, o.kind) || String(o.kind ?? DASH);
    let what;
    if (o.kind === "data") what = dataCell(o.data);
    else if (o.kind === "name") {
      what = html`${linkName(o.name)} <span class="tag">${pick(OP, o.op) || "name"}</span><br><span class="t-caption">owner</span> ${linkAddr(o.address, true)}<br><span class="t-caption">resolves to</span> ${linkAddr(o.target, true)}${isHash(o.salt)
        ? html`<br><span class="t-caption">salt revealed</span> <span class="mono" title="${o.salt}">${shortHash(o.salt)}</span>` : ""}`;
    } else if (o.kind === "name_commit") {
      what = html`${linkAddr(o.address, true)}${isHash(o.commit_hash) ? html`<br><span class="t-caption">pre-commitment</span> <span class="mono" title="${o.commit_hash}">${shortHash(o.commit_hash)}</span>
        <br><span class="t-caption">a hash of the name, a salt, the owner, the target and this output's own policy: it reveals none of them</span>` : ""}`;
    } else what = linkAddr(o.address, true);
    let spent;
    if (o.kind === "data") spent = html`<span class="muted">unspendable</span>`;
    else if (o.spent === true) {
      spent = isHash(o.spent_by) ? html`spent by ${linkTx(o.spent_by)}` : html`spent <span class="muted">(this DNA keeps no index of the spender)</span>`;
    } else if (o.spent === false) {
      if (!confirmed) spent = isHash(o.spent_by) ? html`<span class="muted">not in a block yet;</span> spent by ${linkTx(o.spent_by)}, also waiting` : html`<span class="muted">not in a block yet</span>`;
      else spent = isHash(o.spent_by)
        ? html`<span class="pill ok">unspent</span> <span class="muted">on the chain; spent by</span> ${linkTx(o.spent_by)} <span class="muted">in the mempool</span>`
        : html`<span class="pill ok">unspent</span>`;
    } else if (isHash(o.spent_by)) spent = html`spent by ${linkTx(o.spent_by)}`;
    else if (!confirmed) spent = html`<span class="muted">not in a block yet</span>`;
    else if (archive === true || (known && known.get(o.index) === true)) spent = html`<span class="pill ok">unspent</span>`;
    else if (known && known.get(o.index) === false) spent = html`spent <span class="muted">(this DNA keeps no index of the spender)</span>`;
    else spent = html`<span class="muted">not known to this DNA</span>`;
    return [fmtInt(o.index), kind, what, o.kind === "data" ? html`<span class="muted">no value</span>` : qbq(o.value), spent];
  });
  const status = offMain
    ? html`<span class="pill bad">Not in the main chain</span> the DNA reports a block that is not on the main chain`
    : confirmed
      ? html`<span class="pill ok">Confirmed</span> in block ${linkBlock(Number.isSafeInteger(x.height) ? x.height : null)} of the main chain`
      : x.status === "mempool" ? html`<span class="pill warn">In the mempool</span> not in a block yet` : html`${DASH}`;
  show(html`${heading("Transaction")}
    ${card("Summary", kv([
      ["Transaction id", mono(x.txid && isHash(x.txid) ? x.txid : id)],
      ["Witness id", mono(isHash(x.wtxid) ? x.wtxid : DASH)],
      ["Status", status],
      confirmed ? ["Confirmations", fmtInt(offMain ? x.confirmations : confs(x.confirmations, x.height))] : null,
      confirmed && num(x.time) > 0 ? ["Block time", html`${utc(x.time)} <span class="muted" data-noflash>(${ago(x.time)})</span>`] : null,
      isHash(x.block) ? ["Block hash", html`<a class="mono" href="#/block/${x.block}">${x.block}</a>`] : null,
      confirmed && indexed === false ? ["Spender index", html`<span class="muted">this DNA knows whether an output is spent, not by which transaction</span>`] : null,
      ["Size", html`${fmtBytes(x.size)} <span class="muted">(${fmtInt(x.size)} bytes)</span>`],
      ["Fee", qbq(x.fee)], ["Fee rate", rate],
      exact ? ["Total in", qbq(sumIn)] : null, exact ? ["Total out", qbq(sumOut)] : null,
    ]))}
    ${signers > 0 ? signatureCard(signers, Number.isSafeInteger(x.size) ? x.size : null) : ""}
    ${card(html`Inputs (${fmtInt(ins.length)})`, table([{ t: "#", num: 1 }, { t: "Spends output" }, { t: "From address" }, { t: "Kind" }, { t: "Value", num: 1 }, { t: "Authorization" }], inRows, "No inputs reported."))}
    ${card(html`Outputs (${fmtInt(outs.length)})`, table([{ t: "#", num: 1 }, { t: "Kind" }, { t: "To" }, { t: "Value", num: 1 }, { t: "Status" }], outRows, "No outputs reported."))}
    <p class="t-caption">Amounts and addresses are public on QUBIQOIN. An address is not a person: one person can use many addresses.</p>`, "Transaction " + shortHash(id));
}

/* ------------------------------------------------------------------ address */

async function address(a, t) {
  if (!isAddress(a)) { show(html`${heading("Address")}${stateBox("invalid", "address")}`, "Address"); return; }
  show(html`${heading("Address")}${stateBox("loading", "the address")}`, "Address");
  await knowNetwork();
  const path = "/v1/address/" + a;
  const r = await fetchFor(path, false);
  if (t !== token) return;
  const title = html`<div class="hashbox ex-id"><span class="hash" id="addrText">${a}</span><button class="btn btn-sm" type="button" data-copy="#addrText"><span data-copy-label>Copy</span></button></div>`;
  if (r.state === "unsupported") {
    const [val, miner] = await Promise.all([get("/v1/validate/" + a), get("/v1/miner/" + a)]);
    if (t !== token) return;
    const v = val.state === "ok" ? val.data : null;
    show(html`${heading("Address")}${title}${stateBox("unsupported", "balances, unspent outputs and history of an address")}
      ${card("What this DNA can say", kv([
        ["Format", v ? (v.valid ? html`<span class="pill ok">Valid</span> ${String(v.network ?? "")} address` : html`<span class="pill bad">Not valid</span> ${v.network ? html`an address of ${String(v.network)}, not of this network` : "not an address"}`) : "validation unavailable"],
        v && isHash(v.commitment) ? ["Policy commitment", mono(v.commitment)] : null,
      ]))}
      ${miner.state === "ok" ? card("Mining account", miningKv(miner.data)) : ""}`, "Address");
    return;
  }
  if (r.state !== "ok") { show(html`${heading("Address")}${title}${failure(r, "address")}`, "Address"); return; }
  const d = r.data, bal = d.balance || {};
  // in a live refresh the lists are asked again only when the summary of the address changed
  const sig = JSON.stringify([bal, d.tx_count, d.utxo_count, d.names, d.mining]);
  const same = lastData.get(path + "#sig") === sig;
  lastData.set(path + "#sig", sig);
  const [utxos, hist, names, info] = await Promise.all([fetchFor("/v1/address/" + a + "/utxos?limit=50", same), fetchFor("/v1/address/" + a + "/txs?limit=50", same),
    num(d.names) > 0 ? fetchFor("/v1/names?owner=" + a + "&limit=50", same) : Promise.resolve(null), get("/v1/info", { maxAge: 10000 })]);
  if (t !== token) return;
  const tip = info.state === "ok" && Number.isSafeInteger(info.data.height) ? info.data.height : null;
  const uRows = utxos.state === "ok" ? listOf(utxos.data, "utxos").items.map((u) => {
    const wait = u.reward && tip !== null && Number.isSafeInteger(u.spendable_height) && u.spendable_height > tip;
    return [
      u.reward ? html`${mono(outpointText(u))} <span class="tag">reward</span>` : html`${linkTx(u.txid)}<span class="mono">:${fmtInt(u.index)}</span>`,
      u.kind === "name" && bareName(u.name) ? html`Name ${linkName(u.name)}` : pick(KIND, u.kind) || String(u.kind ?? DASH),
      linkBlock(Number.isSafeInteger(u.height) ? u.height : null), qbq(u.value),
      wait ? html`<span class="pill warn">immature</span> until block ${fmtInt(u.spendable_height)}` : html`<span class="pill ok">spendable</span>`,
    ];
  }) : [];
  const hRows = hist.state === "ok" ? listOf(hist.data, "txs").items.map((x) => [
    x.kind === "reward" ? html`<span class="tag">mining payout</span> <span class="muted">created by consensus, not a transaction</span>` : linkTx(x.txid),
    isHash(x.block) && Number.isSafeInteger(x.height) ? linkBlock(x.block, fmtInt(x.height)) : linkBlock(Number.isSafeInteger(x.height) ? x.height : null),
    num(x.time) > 0 ? html`<span title="${utc(x.time)}" data-noflash>${ago(x.time)}</span>` : DASH, fmtInt(confs(x.confirmations, x.height)),
    toBig(x.received) > 0n ? "+" + qbq(x.received) : DASH, toBig(x.sent) > 0n ? "\u2212" + qbq(x.sent) : DASH,
  ]) : [];
  const nRows = names && names.state === "ok" ? listOf(names.data, "names").items.map((n) => [linkName(n.name), n.state === "active" ? html`<span class="pill ok">Active</span>` : html`<span class="pill warn">In grace</span>`,
    linkAddr(n.target, true), fmtInt(n.expiry)]) : [];
  const more = (res, key) => res.state === "ok" && listOf(res.data, key).next ? html`<p class="t-caption">Showing the first 50. More entries exist on chain.</p>` : "";
  const unconfirmed = toBig(bal.unconfirmed);
  show(html`${heading("Address")}${title}
    <div class="ex-stats glass">
      ${stat("Confirmed balance", qbq(bal.confirmed), "in blocks, mature")}
      ${stat("Immature", qbq(bal.immature), "mining rewards waiting for maturity")}
      ${stat("Unconfirmed", unconfirmed !== null && unconfirmed > 0n ? "+" + qbq(unconfirmed) : qbq(bal.unconfirmed), "net change waiting in the mempool")}
      ${stat("Entries", fmtInt(d.tx_count), Number.isSafeInteger(d.first_seen_height) ? "first seen in block " + fmtInt(d.first_seen_height) : "transactions and mining payouts")}
    </div>
    ${card("Details", kv([
      ["Policy commitment", mono(isHash(d.commitment) ? d.commitment : DASH)],
      ["Unspent outputs", fmtInt(d.utxo_count)],
      ["Q-ID names owned", fmtInt(d.names)],
    ]))}
    ${nRows.length ? card("Q-ID names owned", table([{ t: "Name" }, { t: "State" }, { t: "Resolves to" }, { t: "Expires after block", num: 1 }], nRows, "")) : ""}
    ${card("Mining account", d.mining ? miningKv(d.mining) : html`<p class="ex-empty">No mining credits are waiting for this address.</p>`)}
    ${card("Unspent outputs", html`${utxos.state === "ok" ? table([{ t: "Output" }, { t: "Kind" }, { t: "Block" }, { t: "Value", num: 1 }, { t: "Status" }], uRows, "No unspent outputs.") : failure(utxos, "unspent outputs")}${more(utxos, "utxos")}`)}
    ${card("History", html`${hist.state === "ok" ? table([{ t: "Entry" }, { t: "Block" }, { t: "Time" }, { t: "Confirmations", num: 1 }, { t: "Received", num: 1 }, { t: "Sent", num: 1 }], hRows, "No transactions.") : failure(hist, "history")}${more(hist, "txs")}`,
      html`<span class="t-caption">newest first</span>`)}
    <p class="t-caption">Everything on this page is public and permanent. An address is not a person.</p>`, "Address " + a.slice(0, 14));
}

function miningKv(m) {
  const maturity = per("maturity"), wait = per("payout_interval");
  return kv([
    ["Unpaid credits", qbq(m.unpaid)],
    ["Credited since block", Number.isSafeInteger(m.since) ? linkBlock(m.since) : DASH],
    ["Eligible for payout from block", Number.isSafeInteger(m.next_payout_height) ? fmtInt(m.next_payout_height) : DASH],
    m.estimated_share_ppm !== undefined ? ["Share of credited work", html`${fmtPpm(m.estimated_share_ppm)}${Number.isSafeInteger(m.window) ? html` <span class="muted">over the last ${fmtInt(m.window)} blocks</span>` : ""}`] : null,
    m.recent_shares !== undefined ? ["Credits in that window", html`${fmtInt(m.recent_shares)} <span class="muted">shares and own block headers</span>`] : null,
    m.recent_blocks !== undefined ? ["Blocks found in that window", fmtInt(m.recent_blocks)] : null,
    ["How to read this", html`<span class="muted">Eligibility is not a payment time. An account becomes eligible ${fmtInt(wait)} blocks after its first credit, eligible accounts are paid oldest first, at most ${fmtInt(SPEC.payouts_per_block)} per block, and a payout can be spent ${fmtInt(maturity)} ${plural(maturity, "block", "blocks")} later${network && network !== "mainnet" ? " (the values of this " + network + ")" : ""}.</span>`],
  ]);
}

/* ------------------------------------------------------------------ Q-ID name */

export const NAME_STATE = {
  available: ["Available", "ok", "Nobody has registered this name. It can be registered."],
  active: ["Active", "ok", "The name resolves to its target address."],
  grace: ["In grace", "warn", "The registration has run out and the name no longer resolves. Only its owner can still renew it, until the grace period ends."],
  expired: ["Expired", "bad", "The registration and its grace period are over. The name does not resolve, and anyone can register it again. The last record is shown below."],
  opening_soon: ["Opening soon", "info", "Q-ID registration has not opened on this network yet."],
};

async function name(n, t) {
  const b = bareName(n);
  if (!b) { show(html`${heading("Q-ID name")}${stateBox("invalid", "name. A name is 3 to 32 characters from a-z, 0-9 and single hyphens inside")}`, "Q-ID"); return; }
  show(html`${heading(html`${b}.q`)}${stateBox("loading", "the name")}`, b + ".q");
  await knowNetwork();
  const r = await get("/v1/name/" + b);
  if (t !== token) return;
  if (r.state !== "ok") { show(html`${heading(html`${b}.q`)}${failure(r, "name")}`, b + ".q"); return; }
  const d = r.data, st = pick(NAME_STATE, d.state) || [String(d.state ?? "Unknown").slice(0, 40), "", ""];
  const hist = await get("/v1/name/" + b + "/history");
  if (t !== token) return;
  const page = hist.state === "ok" ? listOf(hist.data, "history") : { items: [], next: null };
  const rows = page.items.map((x) => [
    linkBlock(Number.isSafeInteger(x.height) ? x.height : null), pick(OP, x.op) || String(x.op ?? DASH), linkTx(x.txid), linkAddr(x.owner, true), linkAddr(x.target, true),
  ]);
  const live = d.state === "active" || d.state === "grace";
  const last = d.state === "expired";
  show(html`${heading(html`${b}.q`, "A Q-ID name: a consensus record that maps a readable name to an address.")}
    ${card("Record", kv([
      ["State", html`<span class="pill ${st[1]}">${st[0]}</span> <span class="muted">${st[2]}</span>`],
      typeof d.registrable === "boolean" ? ["Can be registered now", d.registrable
        ? html`Yes <span class="muted">a registration would be accepted in the next block, as far as the name's state goes; it still needs a pre-commitment of the required age</span>`
        : html`No`] : null,
      d.owner ? [last ? "Last owner" : "Owner", linkAddr(d.owner)] : null,
      d.target ? [last ? "Last target (does not resolve)" : d.state === "grace" ? "Target (does not resolve in grace)" : "Resolves to", linkAddr(d.target)] : null,
      Number.isSafeInteger(d.registered) ? ["Registered in block", linkBlock(d.registered)] : null,
      Number.isSafeInteger(d.updated_height) ? ["Record last written in block", linkBlock(d.updated_height)] : null,
      Number.isSafeInteger(d.expiry) ? [live ? "Active until block" : "Was active until block", fmtInt(d.expiry)] : null,
      Number.isSafeInteger(d.grace_end) ? [d.state === "active" || d.state === "grace" ? "Only the owner can renew until block" : "Grace period ended after block", fmtInt(d.grace_end)] : null,
      d.outpoint ? ["Record outpoint", mono(outpointText(d.outpoint))] : null,
      d.fee_to_register !== undefined && d.fee_to_register !== null ? [live ? "Fee to renew" : "Fee to register", qbq(d.fee_to_register)] : null,
    ]))}
    ${card("History", hist.state === "ok"
      ? html`${table([{ t: "Block" }, { t: "Operation" }, { t: "Transaction" }, { t: "Owner" }, { t: "Target" }], rows, "No operations recorded for this name.")}${page.next
        ? html`<p class="t-caption">Showing the newest 50 operations. Older ones exist on chain.</p>` : ""}`
      : failure(hist, "history of a name"), html`<span class="t-caption">newest first</span>`)}`, b + ".q");
}

/* ------------------------------------------------------------------ rich list */

async function richlist(t) {
  const head = () => heading("Rich list: addresses, not people", "The largest balances by address. One person can hold many addresses, and one address can belong to many people, an exchange or a contract. This list says nothing about who owns what.");
  show(html`${head()}${stateBox("loading", "the rich list")}`, "Rich list");
  await knowNetwork();
  const r = await get("/v1/richlist?limit=100");
  if (t !== token) return;
  if (r.state !== "ok") { show(html`${head()}${failure(r, "the rich list")}`, "Rich list"); return; }
  const list = listOf(r.data, "entries", "richlist");
  const rows = list.items.map((x) => [fmtInt(x.rank), linkAddr(x.address), qbq(x.balance), fmtPpm(x.share_ppm)]);
  show(html`${head()}${card("Addresses by balance", html`${table([{ t: "Rank", num: 1 }, { t: "Address" }, { t: "Balance", num: 1 }, { t: "Share of issued", num: 1 }], rows, "No address holds a balance yet.")}
    ${list.next ? html`<p class="t-caption">Showing the 100 largest. More addresses hold a balance.</p>` : ""}`,
    html`<span class="t-caption">balances include immature mining rewards</span>`)}`, "Rich list");
}

/* ------------------------------------------------------------------ distribution */

function emissionChart(height) {
  const pts = [];
  const end = HALVING_INTERVAL * 8;
  for (let h = 0; h <= end; h += HALVING_INTERVAL / 8) pts.push({ x: h, y: Number(issuedAt(h) / 100000000n) });
  return lineChart(pts, {
    label: "Scheduled issuance of QBQ by block height, first eight halving eras", zero: true,
    yFormat: (v) => Math.round(v).toLocaleString("en-US") + " QBQ", xFormat: (v) => "block " + Math.round(v).toLocaleString("en-US"),
    marker: Number.isSafeInteger(height) ? { x: height, label: "now" } : null,
  });
}

async function distribution(t) {
  const head = () => heading("Distribution", "Where every issued QBQ is: in the reward pool, in unpaid mining credits, or in unspent outputs.");
  show(html`${head()}${stateBox("loading", "supply figures")}`, "Distribution");
  await knowNetwork();
  const [s, d] = await Promise.all([get("/v1/supply"), get("/v1/distribution")]);
  if (t !== token) return;
  if (s.state !== "ok") { show(html`${head()}${failure(s, "supply figures")}${card("Emission schedule", html`<div class="ex-chart-wide">${emissionChart(null)}</div>`)}`, "Distribution"); return; }
  const x = s.data;
  const issued = toBig(x.issued), pool = toBig(x.pool), unpaid = toBig(x.unpaid_credits), utxo = toBig(x.utxo_total);
  const holds = issued !== null && pool !== null && unpaid !== null && utxo !== null ? issued === pool + unpaid + utxo : null;
  const next = Number.isSafeInteger(x.next_halving_height) ? x.next_halving_height : null;
  const left = next !== null && Number.isSafeInteger(x.height) ? next - x.height : null;
  const cap = toBig(x.max_supply);
  const bands = d.state === "ok" ? listOf(d.data, "bands").items.filter((b) => num(b.addresses) > 0).map((b) => [
    b.max === null || b.max === undefined || (cap !== null && toBig(b.max) !== null && toBig(b.max) >= cap) ? html`${qbq(b.min)} and above` : html`${qbq(b.min)} to ${qbq(b.max)}`,
    fmtInt(b.addresses), qbq(b.total),
  ]) : [];
  show(html`${head()}
    <div class="ex-stats glass">
      ${stat("Issued so far", qbq(x.issued, { maxDecimals: 3 }), "sum of block subsidies")}
      ${stat("Reward pool", qbq(x.pool, { maxDecimals: 3 }), "waiting to be credited to shares")}
      ${stat("Unpaid credits", qbq(x.unpaid_credits, { maxDecimals: 3 }), "credited to miners, not yet paid out")}
      ${stat("Immature rewards", qbq(x.immature_rewards, { maxDecimals: 3 }), "paid out, not yet spendable")}
      ${stat("In unspent outputs", qbq(x.utxo_total, { maxDecimals: 3 }), "includes immature rewards")}
      ${stat("Nominal cap", qbq(x.max_supply, { maxDecimals: 0 }), "exact issuance: " + qbq(TOTAL_ISSUANCE))}
      ${stat("Block subsidy", qbq(x.subsidy))}
      ${stat("Next halving", next === null ? DASH : "block " + fmtInt(next), left === null ? "" : fmtInt(left) + " blocks from now")}
    </div>
    ${card("Supply invariant", html`<p>${holds === null ? "The figures could not be compared." : holds
      ? html`<span class="pill ok">Holds</span> issued = reward pool + unpaid credits + unspent outputs, to the qubit, at block ${fmtInt(x.height)}: ${fmtInt(issued)} = ${fmtInt(pool)} + ${fmtInt(unpaid)} + ${fmtInt(utxo)} qubit.`
      : html`<span class="pill bad">Does not hold</span> The figures this DNA reports do not add up. That is a fault to report, not a rounding matter.`}</p>`)}
    ${card("Balance bands", d.state === "ok" ? table([{ t: "Balance" }, { t: "Addresses", num: 1 }, { t: "Total held", num: 1 }], bands, "No address holds a balance yet.") : failure(d, "balance bands"),
      html`<span class="t-caption">addresses, not people; empty bands are left out${d.state === "ok" && Number.isSafeInteger(d.data.height) ? "; at block " + fmtInt(d.data.height) + " (rebuilt at most every 30 seconds)" : ""}</span>`)}
    ${card("Emission schedule", html`<div class="ex-chart-wide">${emissionChart(x.height)}</div><p class="t-caption">The schedule, not a forecast of time: 5 QBQ per block, halving every 2,100,000 blocks, until the subsidy reaches zero after block 60,900,000.</p>`)}`, "Distribution");
}

/* ------------------------------------------------------------------ mining statistics */

/* The points of /v1/stats are groups of blocks (one block each on a short chain). Sums over a
   group are divided by its size, so every chart is per block whatever the grouping. */
export function perBlock(points) {
  const pts = points.filter((p) => p && Number.isSafeInteger(p.height));
  return pts.map((p, i) => {
    const size = Math.max(1, i > 0 ? p.height - pts[i - 1].height : pts.length > 1 ? pts[1].height - pts[0].height : 1);
    const div = (v) => (num(v) === null ? null : num(v) / size);
    return { time: num(p.time) > 0 && num(p.time) < 4e10 ? num(p.time) : null, height: p.height, blocks: size, hashrate: num(p.hashrate), difficulty: num(p.difficulty), block_time: num(p.block_time),
      shares: div(p.shares), txs: div(p.txs), fees: div(p.fees), miners: num(p.miners) };
  });
}

async function mining(t) {
  const head = () => heading("Mining statistics", "The last 24 hours as the DNA that serves this explorer recorded them.");
  show(html`${head()}${stateBox("loading", "mining statistics")}`, "Mining statistics");
  await knowNetwork();
  const [st, sh, info] = await Promise.all([get("/v1/stats?range=24h"), get("/v1/shares"), get("/v1/info")]);
  if (t !== token) return;
  if (st.state !== "ok") { show(html`${head()}${failure(st, "mining statistics")}`, "Mining statistics"); return; }
  const pts = perBlock(listOf(st.data, "points").items);
  const group = pts.reduce((a, p) => Math.max(a, p.blocks), 1);
  const series = (k) => pts.map((p) => ({ x: p.time, y: p[k] })).filter((p) => p.x !== null && p.y !== null);
  const clock = (v) => (Number.isFinite(v) && v > 0 && v < 4e10 ? new Date(v * 1000).toISOString().slice(11, 16) + " UTC" : DASH);
  const chart = (title, k, fmt, tone) => html`<section class="glass ex-card"><div class="gk-card-head"><h3>${title}</h3></div>${series(k).length > 1
    ? lineChart(series(k), { label: title + ", last 24 hours", yFormat: fmt, xFormat: clock, tone })
    : html`<p class="ex-empty">Not enough blocks yet for a chart.</p>`}</section>`;
  const i = info.state === "ok" ? info.data : null;
  let shares = failure(sh, "share statistics");
  if (sh.state === "ok") {
    const d = sh.data;
    const recent = listOf(d, "recent").items.slice(0, 8).map((s) => [mono(shortHash(s.hash)), fmtInt(s.height), linkAddr(s.miner, true)]);
    shares = html`${kv([
      ["Shares waiting for a block", fmtInt(d.pending)],
      ["Share difficulty", html`${fmtDifficulty(d.share_difficulty)} <span class="muted">the block difficulty divided by ${fmtInt(SPEC.share_ratio)}</span>`],
      Number.isSafeInteger(d.share_window) ? ["Inclusion window", html`${fmtInt(d.share_window)} blocks <span class="muted">a share not recorded within them is lost</span>`] : null,
      Number.isSafeInteger(d.miners_last_blocks) ? ["Payout addresses credited", html`${fmtInt(d.miners_last_blocks)} <span class="muted">in the last ${fmtInt(d.window)} blocks</span>`] : null,
      Number.isSafeInteger(d.accepted_since_start) ? ["Shares accepted by this DNA", html`${fmtInt(d.accepted_since_start)} <span class="muted">since it started</span>`] : null,
    ])}${recent.length ? html`<h4 class="t-label ex-sub">Newest shares waiting</h4>${table([{ t: "Share" }, { t: "Mined at height", num: 1 }, { t: "Credited to" }], recent, "")}` : ""}`;
  }
  const bt = i ? blockTime(i.block_time_avg, i.block_time_window) : null;
  show(html`${head()}
    ${i ? html`<div class="ex-stats glass">${stat("Network hashrate", fmtHashrate(i.hashrate), "estimate from credited shares")}${stat("Difficulty", fmtDifficulty(i.difficulty))}
      ${stat("Average block time", bt.value, "target " + fmtInt(SPEC.target_spacing) + " s; " + bt.sub)}${stat("Block subsidy", qbq(i.subsidy), "next halving at block " + fmtInt(nextHalvingHeight(Number.isSafeInteger(i.height) ? i.height + 1 : 1)))}</div>` : ""}
    <div class="grid cols-2">
      ${chart("Network hashrate", "hashrate", fmtHashrate, 1)}
      ${chart("Difficulty", "difficulty", (v) => Math.round(v).toLocaleString("en-US"), 3)}
      ${chart("Block time", "block_time", (v) => Math.round(v) + " s", 2)}
      ${chart("Credits per block (shares and the block's own header)", "shares", (v) => v.toLocaleString("en-US", { maximumFractionDigits: 1 }), 4)}
      ${chart(group > 1 ? "Payout addresses credited, per " + group + " blocks" : "Payout addresses credited per block", "miners", (v) => v.toLocaleString("en-US", { maximumFractionDigits: 1 }), 5)}
    </div>
    ${card("Shares", shares)}
    <p class="t-caption">An address is where rewards are paid, not a person or a machine. Hashrate is an estimate: each credited share stands for the share difficulty in hashes.${group > 1 ? " Each point of a chart is an average over " + group + " blocks." : ""}</p>`, "Mining statistics");
}

/* ------------------------------------------------------------------ DNA statistics */

const KIND_DNA = { full: "Full DNA", light: "Light DNA", archive: "Archive DNA", pruned: "Pruned DNA", seed: "Seed DNA", relay: "Relay DNA", unknown: "Unknown" };

async function dna(t) {
  const head = () => heading("DNA statistics", "DNA is what QUBIQOIN Network calls a node. These are the DNA one observer knows about; no observer sees the whole network. No IP address is shown anywhere.");
  show(html`${head()}${stateBox("loading", "DNA statistics")}`, "DNA statistics");
  await knowNetwork();
  const [peers, map] = await Promise.all([get("/v1/peers"), get("/v1/netmap")]);
  if (t !== token) return;
  if (peers.state !== "ok" && map.state !== "ok") { show(html`${head()}${failure(peers, "DNA statistics")}`, "DNA statistics"); return; }
  const nodes = map.state === "ok" ? listOf(map.data, "nodes").items : [];
  const count = (key, names) => {
    const m = new Map();
    nodes.forEach((n) => { const k = typeof n[key] === "string" ? (names ? n[key].toLowerCase() : n[key]) : "unknown"; m.set(k, (m.get(k) || 0) + 1); });
    return [...m.entries()].sort((a, b) => b[1] - a[1]).slice(0, 12).map(([k, v]) => [(names && pick(names, k)) || k.slice(0, 48), fmtInt(v)]);
  };
  const pList = peers.state === "ok" ? listOf(peers.data, "peers").items : [];
  const pRows = pList.map((p) => [
    mono(String(p.id ?? DASH).slice(0, 32)), p.direction === "inbound" || p.inbound === true ? "inbound" : p.direction === "outbound" || p.inbound === false ? "outbound" : DASH, fmtInt(p.height),
    html`<span class="ua">${String(p.user_agent ?? DASH).slice(0, 80)}</span>`, Array.isArray(p.capabilities) ? p.capabilities.map(String).join(", ").slice(0, 60) : DASH,
    num(p.connected_for) === null ? DASH : num(p.connected_for) < 3600 ? "under 1 h" : "about " + Math.round(num(p.connected_for) / 3600) + " h",
    fmtLatency(p.latency_ms),
  ]);
  const pc = peers.state === "ok" ? peers.data : {};
  const counted = Number.isSafeInteger(pc.count) ? pc.count : null;
  // in public mode the node keeps the counts and lists no peer
  const hidden = counted !== null && counted > 0 && pList.length === 0;
  const pSummary = counted === null ? "" : html`<p class="t-small">${fmtInt(counted)} ${plural(counted, "peer", "peers")}${Number.isSafeInteger(pc.inbound) && Number.isSafeInteger(pc.outbound)
    ? html`: ${fmtInt(pc.inbound)} inbound, ${fmtInt(pc.outbound)} outbound` : ""}.${hidden ? " This DNA serves the public explorer in public mode, which keeps these counts and lists no peer." : ""}</p>`;
  const geo = map.state === "ok" && map.data.geography === "country";
  const countries = geo ? listOf(map.data, "countries").items.filter((c) => typeof c.country === "string" && /^[A-Z]{2}$/.test(c.country) && Number.isSafeInteger(c.nodes) && c.nodes > 0) : [];
  const attribution = geo && typeof map.data.geography_attribution === "string" ? map.data.geography_attribution.slice(0, 200) : "";
  show(html`${head()}
    ${map.state === "ok" ? html`<div class="grid cols-3">
      ${card("By kind", table([{ t: "Kind" }, { t: "DNA", num: 1 }], count("kind", KIND_DNA), "No DNA observed."))}
      ${card("By software version", table([{ t: "Version" }, { t: "DNA", num: 1 }], count("version"), "No DNA observed."))}
      ${card("By state", table([{ t: "State" }, { t: "DNA", num: 1 }], count("state"), "No DNA observed."))}</div>
      ${card("By country", geo
        ? html`${table([{ t: "Country" }, { t: "DNA counted", num: 1 }], countries.slice(0, 50).map((c) => [c.country, fmtInt(c.nodes)]), "No DNA with a known country.")}
          <p class="t-caption">Counts per country only: no DNA is tied to a country, and DNA whose country is not known are not counted.${attribution ? " Country data: " + attribution + "." : ""}</p>`
        : html`<p class="ex-empty">This observer publishes no countries: it runs without a country table, which is the default.</p>`)}` : failure(map, "the observed DNA")}
    ${card("Peers of this DNA", peers.state === "ok"
      ? html`${pSummary}${hidden ? "" : table([{ t: "Peer id" }, { t: "Direction" }, { t: "Height at connection", num: 1 }, { t: "Software" }, { t: "Capabilities" }, { t: "Connected for", num: 1 }, { t: "Round trip" }], pRows, "This DNA has no peers right now.")}`
      : failure(peers, "peer list"), html`<span class="t-caption">ids are keyed hashes, not addresses; connection times are rounded to the hour, round trips up to 10 ms</span>`)}
    <p><a class="btn btn-sm" href="/network/#map">Open the DNA Map</a></p>`, "DNA statistics");
}

/* ------------------------------------------------------------------ network security status */

const STATUS = {
  ok: ["No indicator is past its threshold", "ok"],
  degraded: ["Degraded: an indicator is past a published threshold", "warn"],
  warning: ["Warning: an indicator is past a warning threshold", "bad"],
};
const pct = (v) => fmtPpm(v);
const blocksOf = (v) => fmtInt(v) + (v === 1 ? " block" : " blocks");
const secs = (v) => fmtInt(Math.round(v)) + " s";
const THRESHOLD = {
  block_time_min: ["Average block time, lower bound", secs], block_time_max: ["Average block time, upper bound", secs],
  top1_share_degraded_ppm: ["Largest payout address, degraded from", pct], top1_share_warning_ppm: ["Largest payout address, warning from", pct],
  top3_share_degraded_ppm: ["Three largest together, degraded from", pct],
  reorg_degraded_depth: ["Reorganization depth, degraded from", blocksOf], reorg_warning_depth: ["Reorganization depth, warning from", blocksOf],
  hashrate_change_24h_degraded_ppm: ["Hashrate change in 24 h, degraded at", pct],
  concentration_window_blocks: ["Window for credited work", blocksOf], hashrate_window_blocks: ["Window for the hashrate estimate", blocksOf],
  concentration_min_blocks: ["Credited work judged from", (v) => "block " + fmtInt(v)],
  block_time_window_blocks: ["Window for the average block time", (v) => fmtInt(v) + (v === 1 ? " interval" : " intervals")],
  block_time_min_intervals: ["Block time judged from", (v) => fmtInt(v) + (v === 1 ? " interval" : " intervals")],
  peers_min: ["Peers of the observer, at least", (v) => fmtInt(v)],
};
/* Seeds as the node reports them: counts and a state, never a name or an address. */
const SEED_STATE = {
  none: "this DNA was started without seeds", not_asked: "not asked yet", resolving: "being asked now",
  answering: "answering", not_answering: "not answering",
};
function seedRows(s) {
  if (!s || typeof s !== "object" || Array.isArray(s)) return [];
  const state = pick(SEED_STATE, s.state);
  return [
    ["Configured", fmtInt(s.configured)],
    ["State", state || (typeof s.state === "string" ? s.state.replace(/[^a-z_]/g, "").replace(/_/g, " ").slice(0, 24) : DASH)],
    ["Lookups made", fmtInt(s.resolutions)],
    ["Answers received", fmtInt(s.answers)],
  ];
}

export function healthBody(h) {
  const st = pick(STATUS, h.status) || [String(h.status ?? "Unknown").slice(0, 60), ""];
  const th = h.thresholds && typeof h.thresholds === "object" ? h.thresholds : {};
  const top1 = toBig(h.top1_share_ppm), top3 = toBig(h.top3_share_ppm);
  const past = (v, key) => v !== null && Number.isSafeInteger(th[key]) && v >= BigInt(th[key]);
  const concentrated = past(top1, "top1_share_degraded_ppm") || past(top3, "top3_share_degraded_ppm");
  // the node words its reasons in parts per million; a reader gets a percentage
  const reasons = Array.isArray(h.reasons) ? h.reasons.filter((r) => typeof r === "string").slice(0, 8)
    .map((r) => r.slice(0, 200).replace(/\b(\d{1,9}) ppm\b/g, (m, v) => fmtPpm(Number(v)))) : [];
  const versions = h.versions && typeof h.versions === "object" ? Object.entries(h.versions).filter(([, v]) => Number.isSafeInteger(v)).slice(0, 12) : [];
  const seeds = seedRows(h.seeds);
  const thRows = Object.keys(th).filter((k) => /^[a-z0-9_]{1,48}$/.test(k) && typeof th[k] === "number" && Number.isFinite(th[k]) && Math.abs(th[k]) < 1e15).slice(0, 24)
    .map((k) => (pick(THRESHOLD, k) ? [THRESHOLD[k][0], THRESHOLD[k][1](th[k])] : [k.replace(/_/g, " "), /ppm$/.test(k) ? fmtPpm(th[k]) : fmtInt(Math.round(th[k]))]));
  const change = toBig(h.hashrate_change_24h_ppm);
  const windowBlocks = Number.isSafeInteger(th.concentration_window_blocks) ? th.concentration_window_blocks : 720;
  const minIntervals = Number.isSafeInteger(th.block_time_min_intervals) ? th.block_time_min_intervals : 20;
  const minBlocks = Number.isSafeInteger(th.concentration_min_blocks) ? th.concentration_min_blocks : 20;
  const timeYoung = Number.isSafeInteger(h.block_time_window) ? h.block_time_window < minIntervals : Number.isSafeInteger(h.height) && h.height < minIntervals;
  const workYoung = Number.isSafeInteger(h.height) && h.height < minBlocks;
  const bt = blockTime(h.block_time_avg, h.block_time_window);
  return html`
    <div class="notice ${st[1] === "ok" ? "ok" : st[1] === "bad" ? "bad" : "warn"}" role="status" data-health="${String(h.status ?? "")}"><div><b>${st[0]}.</b>
      ${reasons.map((r) => html`<span class="health-reason">${r.charAt(0).toUpperCase() + r.slice(1)}.</span>`)}
      ${concentrated ? " A large part of recent work is credited to very few payout addresses. That is expected right after launch and on small networks, and it means the network depends on few miners for now." : ""}
      ${timeYoung ? ` The block time is not judged yet: it needs ${fmtInt(minIntervals)} intervals between blocks, not counting the wait before block 1.` : ""}
      ${workYoung ? ` The concentration of work is not judged before block ${fmtInt(minBlocks)}.` : ""}
      This is a list of measured indicators and the published thresholds they are compared with. It is not a score, and it is one observer's view.</div></div>
    <div class="ex-stats glass">
      ${stat("Network hashrate", fmtHashrate(h.hashrate), change === null ? "24 h change: not enough history" : "24 h change: " + (change > 0n ? "+" : "") + fmtPpm(change))}
      ${stat("Average block time", bt.value, "target " + fmtInt(SPEC.target_spacing) + " s; " + bt.sub)}
      ${stat("Largest payout address", fmtPpm(h.top1_share_ppm), "share of credited work, last " + fmtInt(windowBlocks) + " blocks")}
      ${stat("Three largest together", fmtPpm(h.top3_share_ppm), "share of credited work, last " + fmtInt(windowBlocks) + " blocks")}
      ${stat("Reorganizations, 24 h", h.reorgs_24h ? fmtInt(h.reorgs_24h.count) : DASH, h.reorgs_24h ? "deepest: " + blocksOf(h.reorgs_24h.max_depth) : "")}
      ${stat("DNA observed", fmtInt(h.nodes_observed), Number.isSafeInteger(h.peers) ? fmtInt(h.peers) + " connected to this observer" : "by this observer")}
    </div>
    <div class="grid cols-3">
      ${card("Published thresholds", table([{ t: "Threshold" }, { t: "Value", num: 1 }], thRows, "This DNA published no thresholds."))}
      ${card("Software versions", table([{ t: "Version" }, { t: "DNA", num: 1 }], versions.map(([k, v]) => [String(k).slice(0, 48), fmtInt(v)]), "No versions reported."))}
      ${card("Seeds of this DNA", seeds.length ? html`${kv(seeds)}<p class="t-caption">Counts only: the DNA names no seed and no address.</p>` : html`<p class="ex-empty">Not reported by this DNA.</p>`)}
    </div>
    <p class="t-caption">Payout addresses are not people or machines: one miner can use several addresses and one address can stand for many machines, so concentration by address is an indication, not a measurement of control. The thresholds are the node software's published opinion, not consensus.</p>`;
}

async function security(t) {
  const head = () => heading("Network security status", "Real indicators from one observer, each next to the threshold it is judged by. No percentage score.");
  show(html`${head()}${stateBox("loading", "network health")}`, "Network security status");
  await knowNetwork();
  const r = await get("/v1/health");
  if (t !== token) return;
  if (r.state !== "ok") { show(html`${head()}${failure(r, "network health")}`, "Network security status"); return; }
  show(html`${head()}${healthBody(r.data)}`, "Network security status");
}

/* ------------------------------------------------------------------ search and routing */

function go(route) { if (location.hash === route) run(); else location.hash = route; }

async function search(text) {
  const q = String(text || "").trim().replace(/\s+/g, "");
  if (!q) return;
  const lower = q.toLowerCase();
  if (/^\d{1,12}$/.test(q)) return go("#/block/" + q);
  if (isAddress(lower)) return go("#/address/" + lower);
  if (/\.q$/.test(lower) && bareName(lower)) return go("#/name/" + bareName(lower));
  if (isHash(lower)) {
    const t = ++token;
    show(html`${heading("Search")}${stateBox("loading", "the search result")}`, "Search");
    const b = await get("/v1/block/" + lower);
    if (t !== token) return;
    if (b.state === "ok") return go("#/block/" + lower);
    if (b.state === "unavailable") { show(html`${heading("Search")}${failure(b, "search result")}`, "Search"); return; }
    return go("#/tx/" + lower);
  }
  if (isName(lower)) return go("#/name/" + lower);
  token += 1;
  if (tabs) tabs.querySelectorAll("a").forEach((a) => a.removeAttribute("aria-current"));
  show(html`${heading("Search")}<div class="state-box" role="status" data-state="nothing"><h3 class="t-h3">Nothing to search for</h3>
    <p>That is not a block height, a 64-character block hash or transaction id, an address (on mainnet it starts with <code>qbq1</code>) or a Q-ID name such as <code>alex.q</code>.</p></div>`, "Search");
}

const ROUTES = { richlist, distribution, mining, dna, security };

/* One guard for every view: whatever a view throws on an answer it did not expect becomes a
   state of the page. Without it the exception would be lost and the loading skeleton would stay. */
function guarded(view_, t, what) {
  Promise.resolve().then(view_).catch(() => {
    if (t === token) show(html`${heading("Explorer")}${stateBox("unreadable", what)}`, "");
  });
}

function where() {
  const parts = location.hash.replace(/^#\/?/, "").split("/");
  let arg = parts[1] || "";
  try { arg = decodeURIComponent(arg); } catch (e) { arg = ""; }
  return { key: parts[0] || "home", arg };
}

/* The views that follow the tip by themselves; on the others the live indicator is hidden. */
function followsTip(key, arg) { return key === "home" || key === "miners" || key === "block" || key === "tx" || key === "address" || (key === "blocks" && !arg); }

function run() {
  const { key, arg } = where();
  const t = ++token;
  const tab = key === "block" ? "blocks" : key;
  if (tabs) tabs.querySelectorAll("a").forEach((a) => {
    if (a.getAttribute("data-route") === tab) a.setAttribute("aria-current", "page"); else a.removeAttribute("aria-current");
  });
  if (liveInd) liveInd.classList.toggle("is-static", !followsTip(key, arg));
  dispatch(key, arg, t);
}

function dispatch(key, arg, t) {
  const route = pick(ROUTES, key);
  if (key === "block") guarded(() => block(/^\d+$/.test(arg) ? arg : arg.toLowerCase(), t), t, "this block");
  else if (key === "blocks") guarded(() => blocks(arg, t), t, "the block list");
  else if (key === "miners") guarded(() => miners(arg, t), t, "miner rankings");
  else if (key === "tx") guarded(() => tx(arg.toLowerCase(), t), t, "this transaction");
  else if (key === "address") guarded(() => address(arg.toLowerCase(), t), t, "this address");
  else if (key === "name") guarded(() => name(arg, t), t, "this name");
  else if (route) guarded(() => route(t), t, "this view");
  else guarded(() => home(t), t, "the latest blocks");
}

if (view) {
  window.addEventListener("hashchange", () => {
    run();
    if (tabs) tabs.scrollIntoView({ block: "nearest" });
    view.focus?.({ preventScroll: true });
  });
  const form = document.getElementById("exSearch");
  const find = (text) => search(text).catch(() => show(html`${heading("Search")}${stateBox("unreadable", "this search")}`, "Search"));
  if (form) form.addEventListener("submit", (e) => { e.preventDefault(); find(document.getElementById("exQ").value); });
  view.addEventListener("click", (e) => { if (e.target.closest && e.target.closest('[data-act="retry"]')) { resume(); run(); } });
  const q0 = new URLSearchParams(location.search).get("q");
  if (q0) {
    const box = document.getElementById("exQ");
    if (box) box.value = q0.slice(0, 200);
    history.replaceState(null, "", location.pathname + location.hash);
    find(q0.slice(0, 200));
  } else run();
  // any view that shows "unavailable" tries again when the DNA is back
  window.addEventListener("qbq-info", (e) => { if (e.detail && view.querySelector('[data-state="unavailable"]')) { resume(); run(); } });
  /* The heartbeat of site.js saw the tip or the mempool change: the view on screen fetches again
     what that can have changed (live.js, refreshOn) and merges it in place. */
  let lastLive = 0;
  window.addEventListener("qbq-live", (e) => {
    const d = e.detail;
    if (!d || !d.tip) return;
    tipHeight = d.tip.height;
    const { key, arg } = where();
    // Rankings use a tip-relative block window, like the first page of the block list.
    const why = key === "miners" ? refreshOn("blocks", "", d.change)
      : refreshOn(key, arg, d.change, { pending: txPending, sinceLast: Date.now() - lastLive });
    if (!why || document.hidden) return;
    // a view that is still loading, or waits for the DNA to come back, is left to its own path
    if (view.querySelector('[aria-busy="true"], [data-state="unavailable"], [data-state="nothing"]')) return;
    lastLive = Date.now();
    const t = ++token;
    liveToken = t;
    live = { why, reorg: !!d.change.reorg };
    dispatch(key, arg, t);
  });
}
