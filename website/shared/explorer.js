/* The QUBIQOIN explorer: one page, hash-routed, on the REST API of docs/spec/api.md.

   QUBIQOIN is a transparent chain, so this explorer shows everything: inputs with the outputs
   they spend, values, addresses, name operations and DATA payloads.

   Routes: #/  #/block/<height|hash>  #/tx/<txid>  #/address/<address>  #/name/<name>
           #/richlist  #/distribution  #/mining  #/dna  #/security

   Every view has every state: loading (bounded by the request timeout), not found, API
   unavailable, and "archive index not available on this node" (HTTP 501).

   Safety: all markup is built with the html tag of api.js, which escapes every interpolated
   value. Names, DATA payloads and user agents are attacker-controlled text. Only values that
   pass a validator (hex, height, address, name) are ever put into a link or a request path.

   Shapes the API contract leaves open are read tolerantly and noted here: paginated lists are
   { items, next }; an address's unspent outputs are { txid, index, value, kind, height,
   reward, spendable_height }; its history rows are { txid, height, time, received, sent };
   /v1/stats is { points: [...] }; /v1/health carries `thresholds` as a map of numbers. */
import {
  config, get, resume, listOf, html, setHTML, isHash, isHex, isAddress, isHeight, isName, bareName, toBig, num,
  fmtInt, qbq, fmtBytes, fmtHashrate, fmtDifficulty, fmtDuration, fmtPpm, ago, utc, shortHash, addressOf, hrpFor, dataText,
} from "./api.js";
import { issuedAt, nextHalvingHeight, subsidyAt, HALVING_INTERVAL, TOTAL_ISSUANCE } from "./calc.js";
import { lineChart } from "./charts.js";

const view = document.getElementById("view");
const tabs = document.getElementById("exTabs");
let token = 0;
let network = null;

/* ------------------------------------------------------------------ small parts */

const DASH = "\u2014";
const mono = (s) => html`<span class="mono">${s}</span>`;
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

function kv(rows) {
  return html`<dl class="kv">${rows.filter(Boolean).map(([k, v]) => html`<div><dt>${k}</dt><dd>${v}</dd></div>`)}</dl>`;
}
function card(title, body, extra) {
  return html`<section class="glass ex-card"><div class="card-head"><h3 class="t-h3">${title}</h3>${extra || ""}</div>${body}</section>`;
}
function table(heads, rows, empty) {
  if (!rows.length) return html`<p class="ex-empty">${empty}</p>`;
  return html`<div class="table-wrap"><table class="data"><thead><tr>${heads.map((h) => html`<th scope="col" class="${h.num ? "num" : ""}">${h.t}</th>`)}</tr></thead>
    <tbody>${rows.map((r) => html`<tr>${r.map((c, i) => html`<td data-label="${heads[i].t}" class="${heads[i].num ? "num" : ""}">${c}</td>`)}</tr>`)}</tbody></table></div>`;
}
function stat(label, value, sub) { return html`<div class="ex-stat"><span>${label}</span><b class="tnum">${value}</b>${sub ? html`<em>${sub}</em>` : ""}</div>`; }

function heading(title, sub) {
  return html`<div class="ex-head"><h2 class="t-h2" tabindex="-1" id="exTitle">${title}</h2>${sub ? html`<p class="t-small">${sub}</p>` : ""}</div>`;
}

/* The four states that are not data. */
function stateBox(kind, what) {
  if (kind === "loading") {
    return html`<div class="state-box" role="status" aria-busy="true"><span class="skel state-skel">Loading</span><span class="skel state-skel short">Loading</span><span class="sr-only">Loading ${what}</span></div>`;
  }
  if (kind === "not_found") {
    return html`<div class="state-box" role="status"><h3 class="t-h3">Not found</h3><p>No ${what} with that identifier is known to this DNA. Check the value, or search again.</p></div>`;
  }
  if (kind === "unsupported") {
    return html`<div class="state-box" role="status"><h3 class="t-h3">Archive index not available on this node</h3>
      <p>The DNA that serves this explorer does not keep the index this view needs (${what}). A DNA (full node) with the <code>archive</code> capability serves it. Blocks, transactions and name lookups still work here.</p></div>`;
  }
  if (kind === "invalid") {
    return html`<div class="state-box" role="status"><h3 class="t-h3">Not a valid request</h3><p>The DNA refused this ${what}. Check the value and search again.</p></div>`;
  }
  return html`<div class="state-box" role="status"><h3 class="t-h3">Network data unavailable</h3>
    <p>${config.launched
      ? "The DNA that serves this explorer did not answer. Nothing is shown rather than old or invented data."
      : "Pre-launch: the QUBIQOIN Network has not launched, so there are no blocks, transactions or addresses to show yet."}</p>
    <p><button class="btn btn-sm" type="button" data-act="retry">Try again</button></p></div>`;
}
function failure(result, what) { return stateBox(result.state === "ok" ? "unavailable" : result.state, what); }

function show(markup, title) {
  setHTML(view, markup);
  document.title = (title ? title + " | " : "") + "QUBIQOIN Explorer";
}

async function knowNetwork() {
  if (network) return network;
  const r = await get("/v1/info", { maxAge: 10000 });
  if (r.state === "ok" && typeof r.data.network === "string") network = r.data.network;
  return network;
}

/* ------------------------------------------------------------------ home */

async function home(t, quiet) {
  if (!quiet) show(html`${heading("Latest blocks")}${stateBox("loading", "the latest blocks")}`, "");
  const [info, blocks, pool] = await Promise.all([get("/v1/info"), get("/v1/blocks?limit=15"), get("/v1/mempool")]);
  if (t !== token) return;
  if (info.state !== "ok") { show(html`${heading("Latest blocks")}${failure(info, "chain data")}`, ""); return; }
  const i = info.data;
  network = typeof i.network === "string" ? i.network : network;
  const stats = html`<div class="ex-stats glass">
    ${stat("Block height", fmtInt(i.height), i.synced === false ? "this DNA is still syncing" : "")}
    ${stat("Network hashrate", fmtHashrate(i.hashrate), "estimate")}
    ${stat("Difficulty", fmtDifficulty(i.difficulty))}
    ${stat("Average block time", num(i.block_time_avg) > 0 ? fmtDuration(i.block_time_avg) : DASH, "last 90 blocks")}
    ${stat("Issued", qbq(i.issued, { maxDecimals: 0 }), "of 21,000,000 nominal")}
    ${stat("Reward pool", qbq(i.pool, { maxDecimals: 2 }), "not yet credited")}
    ${stat("Block subsidy", qbq(i.subsidy))}
    ${stat("Mempool", i.mempool ? fmtInt(i.mempool.count) + " tx" : DASH, i.mempool ? fmtBytes(i.mempool.bytes) : "")}
  </div>`;
  const rows = blocks.state === "ok" ? listOf(blocks.data, "blocks").items.map((b) => [
    linkBlock(b.height), linkBlock(b.hash), ago(b.timestamp),
    fmtInt(Array.isArray(b.txs) ? b.txs.length : b.txs), fmtInt(b.shares), fmtInt(b.share_miners), qbq(b.fees), fmtBytes(b.size),
  ]) : [];
  const blocksCard = blocks.state === "ok"
    ? table([{ t: "Height" }, { t: "Hash" }, { t: "Age" }, { t: "Transactions", num: 1 }, { t: "Shares", num: 1 }, { t: "Share miners", num: 1 }, { t: "Fees", num: 1 }, { t: "Size", num: 1 }], rows, "No blocks yet.")
    : failure(blocks, "block list");
  let mem = failure(pool, "mempool");
  if (pool.state === "ok") {
    const txs = listOf(pool.data, "txs").items.slice(0, 10).map((x) => [linkTx(x.txid), qbq(x.fee), fmtBytes(x.size), fmtInt(Array.isArray(x.inputs) ? x.inputs.length : x.inputs), fmtInt(Array.isArray(x.outputs) ? x.outputs.length : x.outputs)]);
    mem = html`${kv([["Waiting transactions", fmtInt(pool.data.count)], ["Total size", fmtBytes(pool.data.bytes)]])}
      ${table([{ t: "Transaction" }, { t: "Fee", num: 1 }, { t: "Size", num: 1 }, { t: "Inputs", num: 1 }, { t: "Outputs", num: 1 }], txs, "The mempool is empty: no transaction is waiting.")}`;
  }
  show(html`${heading("Latest blocks", "Each block adds its subsidy and fees to the reward pool; every share a block records credits its miner a slice of that pool.")}
    ${stats}${card("Blocks", blocksCard)}${card("Mempool", mem, html`<span class="t-caption">highest fee rate first</span>`)}`, "");
}

/* ------------------------------------------------------------------ block */

async function block(id, t) {
  if (!(isHeight(id) || isHash(id))) { show(html`${heading("Block")}${stateBox("invalid", "block identifier")}`, "Block"); return; }
  show(html`${heading("Block")}${stateBox("loading", "the block")}`, "Block");
  await knowNetwork();
  const r = await get("/v1/block/" + id);
  if (t !== token) return;
  if (r.state !== "ok") { show(html`${heading("Block")}${failure(r, "block")}`, "Block"); return; }
  const b = r.data;
  const h = Number.isSafeInteger(b.height) ? b.height : null;
  const payouts = listOf(b.payouts).items.map((p) => [fmtInt(p.index), linkAddr(p.address), qbq(p.value), mono(outpointText(p.outpoint))]);
  const txs = listOf(b.txs).items.map((x) => [linkTx(x.txid), fmtInt(Array.isArray(x.inputs) ? x.inputs.length : x.inputs), fmtInt(Array.isArray(x.outputs) ? x.outputs.length : x.outputs), qbq(x.fee), fmtBytes(x.size)]);
  const nav = html`<nav class="ex-pager" aria-label="Neighbouring blocks">
    ${h !== null && h > 0 ? html`<a class="btn btn-sm" href="#/block/${h - 1}">Previous block</a>` : ""}
    ${h !== null && num(b.confirmations) > 1 ? html`<a class="btn btn-sm" href="#/block/${h + 1}">Next block</a>` : ""}</nav>`;
  show(html`${heading(html`Block ${h === null ? "" : fmtInt(h)}`)}
    ${card("Header", kv([
      ["Hash", mono(isHash(b.hash) ? b.hash : DASH)],
      ["Height", fmtInt(b.height)],
      ["Time", html`${utc(b.timestamp)} <span class="muted">(${ago(b.timestamp)})</span>`],
      ["Confirmations", fmtInt(b.confirmations)],
      ["Previous block", isHash(b.prev) ? html`<a class="mono" href="#/block/${b.prev}">${b.prev}</a>` : DASH],
      ["Miner of the header", commitmentAddr(b.miner)],
      ["Difficulty", fmtDifficulty(b.difficulty)],
      ["Nonce", mono(String(b.nonce ?? DASH))],
      ["Version", fmtInt(b.version)],
      ["Size", fmtBytes(b.size)],
      ["Transaction root", mono(isHash(b.tx_root) ? b.tx_root : DASH)],
      ["Witness root", mono(isHash(b.witness_root) ? b.witness_root : DASH)],
      ["Share root", mono(isHash(b.share_root) ? b.share_root : DASH)],
      ["Header MMR root", mono(isHash(b.mmr_root) ? b.mmr_root : DASH)],
      ["Filter hash", mono(isHash(b.filter_hash) ? b.filter_hash : DASH)],
      ["Payout digest", mono(isHash(b.payout_digest) ? b.payout_digest : DASH)],
    ]))}
    ${card("Rewards", kv([
      ["Subsidy", qbq(b.subsidy)], ["Fees", qbq(b.fees)], ["Reward pool after this block", qbq(b.pool_after)],
      ["Shares credited", html`${fmtInt(b.shares)} <span class="muted">besides the block's own header</span>`], ["Distinct share miners", fmtInt(b.share_miners)],
    ]))}
    ${card("Payouts", table([{ t: "Index", num: 1 }, { t: "Address" }, { t: "Value", num: 1 }, { t: "Reward outpoint" }], payouts, "This block paid no account. Payouts are made when accounts become eligible."),
      html`<span class="t-caption">reward outputs created by consensus; spendable after maturity</span>`)}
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

async function tx(id, t) {
  if (!isHash(id)) { show(html`${heading("Transaction")}${stateBox("invalid", "transaction id")}`, "Transaction"); return; }
  show(html`${heading("Transaction")}${stateBox("loading", "the transaction")}`, "Transaction");
  const r = await get("/v1/tx/" + id);
  if (t !== token) return;
  if (r.state !== "ok") { show(html`${heading("Transaction")}${failure(r, "transaction")}`, "Transaction"); return; }
  const x = r.data;
  const ins = listOf(x.inputs).items, outs = listOf(x.outputs).items;
  let sumIn = 0n, sumOut = 0n, exact = true;
  ins.forEach((i) => { const v = toBig(i.value); if (v === null) exact = false; else sumIn += v; });
  outs.forEach((o) => { if (o.kind === "data") return; const v = toBig(o.value); if (v === null) exact = false; else sumOut += v; });
  const fee = toBig(x.fee), size = num(x.size);
  const rate = fee !== null && size > 0 ? fmtInt(fee * 1000n / BigInt(Math.round(size))) + " qubit per 1,000 bytes" : DASH;
  const inRows = ins.map((i, n) => [
    fmtInt(n),
    i.kind === "reward" ? html`${mono(outpointText(i))} <span class="tag">reward output</span>` : isHash(i.txid) ? html`<a class="mono" href="#/tx/${i.txid}">${shortHash(i.txid)}:${fmtInt(i.index)}</a>` : DASH,
    linkAddr(i.address, true), KIND[i.kind] || String(i.kind ?? DASH), qbq(i.value),
    html`branch ${fmtInt(i.branch)}, ${fmtInt(i.signers)} ${i.signers === 1 ? "signer" : "signers"}`,
  ]);
  const outRows = outs.map((o) => {
    const kind = KIND[o.kind] || String(o.kind ?? DASH);
    let what;
    if (o.kind === "data") what = dataCell(o.data);
    else if (o.kind === "name") what = html`${linkName(o.name)} <span class="tag">${OP[o.op] || "name"}</span><br><span class="t-caption">owner</span> ${linkAddr(o.address, true)}<br><span class="t-caption">resolves to</span> ${linkAddr(o.target, true)}`;
    else what = linkAddr(o.address, true);
    const spent = o.kind === "data" ? html`<span class="muted">unspendable</span>` : isHash(o.spent_by) ? html`spent by ${linkTx(o.spent_by)}` : html`<span class="pill ok">unspent</span>`;
    return [fmtInt(o.index), kind, what, o.kind === "data" ? html`<span class="muted">no value</span>` : qbq(o.value), spent];
  });
  const status = x.status === "confirmed"
    ? html`<span class="pill ok">Confirmed</span> in block ${linkBlock(Number.isSafeInteger(x.height) ? x.height : null)}`
    : x.status === "mempool" ? html`<span class="pill warn">In the mempool</span> not in a block yet` : html`${DASH}`;
  show(html`${heading("Transaction")}
    ${card("Summary", kv([
      ["Transaction id", mono(x.txid && isHash(x.txid) ? x.txid : id)],
      ["Witness id", mono(isHash(x.wtxid) ? x.wtxid : DASH)],
      ["Status", status],
      x.status === "confirmed" ? ["Confirmations", fmtInt(x.confirmations)] : null,
      isHash(x.block) ? ["Block hash", html`<a class="mono" href="#/block/${x.block}">${x.block}</a>`] : null,
      ["Size", html`${fmtBytes(x.size)} <span class="muted">(${fmtInt(x.size)} bytes; each signer adds two post-quantum signatures, about 37 kB)</span>`],
      ["Fee", qbq(x.fee)], ["Fee rate", rate],
      exact ? ["Total in", qbq(sumIn)] : null, exact ? ["Total out", qbq(sumOut)] : null,
    ]))}
    ${card(html`Inputs (${fmtInt(ins.length)})`, table([{ t: "#", num: 1 }, { t: "Spends output" }, { t: "From address" }, { t: "Kind" }, { t: "Value", num: 1 }, { t: "Authorisation" }], inRows, "No inputs reported."))}
    ${card(html`Outputs (${fmtInt(outs.length)})`, table([{ t: "#", num: 1 }, { t: "Kind" }, { t: "To" }, { t: "Value", num: 1 }, { t: "Status" }], outRows, "No outputs reported."))}
    <p class="t-caption">Amounts and addresses are public on QUBIQOIN. An address is not a person: one person can use many addresses.</p>`, "Transaction " + shortHash(id));
}

/* ------------------------------------------------------------------ address */

async function address(a, t) {
  if (!isAddress(a)) { show(html`${heading("Address")}${stateBox("invalid", "address")}`, "Address"); return; }
  show(html`${heading("Address")}${stateBox("loading", "the address")}`, "Address");
  const r = await get("/v1/address/" + a);
  if (t !== token) return;
  const title = html`<div class="hashbox ex-id"><span class="hash" id="addrText">${a}</span><button class="btn btn-sm" type="button" data-copy="#addrText"><span data-copy-label>Copy</span></button></div>`;
  if (r.state === "unsupported") {
    const [val, miner] = await Promise.all([get("/v1/validate/" + a), get("/v1/miner/" + a)]);
    if (t !== token) return;
    const v = val.state === "ok" ? val.data : null;
    show(html`${heading("Address")}${title}${stateBox("unsupported", "balances, unspent outputs and history of an address")}
      ${card("What this DNA can say", kv([
        ["Format", v ? (v.valid ? html`<span class="pill ok">Valid</span> ${String(v.network ?? "")} address` : html`<span class="pill bad">Not valid</span>`) : "validation unavailable"],
        v && isHash(v.commitment) ? ["Policy commitment", mono(v.commitment)] : null,
      ]))}
      ${miner.state === "ok" ? card("Mining account", miningKv(miner.data)) : ""}`, "Address");
    return;
  }
  if (r.state !== "ok") { show(html`${heading("Address")}${title}${failure(r, "address")}`, "Address"); return; }
  const d = r.data, bal = d.balance || {};
  const [utxos, hist] = await Promise.all([get("/v1/address/" + a + "/utxos?limit=50"), get("/v1/address/" + a + "/txs?limit=50")]);
  if (t !== token) return;
  const uRows = utxos.state === "ok" ? listOf(utxos.data, "utxos").items.map((u) => [
    u.reward ? html`${mono(outpointText(u))} <span class="tag">reward</span>` : html`${linkTx(u.txid)}<span class="mono">:${fmtInt(u.index)}</span>`,
    KIND[u.kind] || String(u.kind ?? DASH), linkBlock(Number.isSafeInteger(u.height) ? u.height : null), qbq(u.value),
  ]) : [];
  const hRows = hist.state === "ok" ? listOf(hist.data, "txs").items.map((x) => [
    linkTx(x.txid), linkBlock(Number.isSafeInteger(x.height) ? x.height : null, Number.isSafeInteger(x.height) ? fmtInt(x.height) : "mempool"), utc(x.time),
    toBig(x.received) > 0n ? "+" + qbq(x.received) : DASH, toBig(x.sent) > 0n ? "\u2212" + qbq(x.sent) : DASH,
  ]) : [];
  const more = (res) => res.state === "ok" && listOf(res.data).next ? html`<p class="t-caption">Showing the first 50. Older entries exist on chain.</p>` : "";
  show(html`${heading("Address")}${title}
    <div class="ex-stats glass">
      ${stat("Confirmed balance", qbq(bal.confirmed), "spendable")}
      ${stat("Immature", qbq(bal.immature), "mining rewards waiting for maturity")}
      ${stat("Unconfirmed", qbq(bal.unconfirmed), "in the mempool")}
      ${stat("Transactions", fmtInt(d.tx_count), Number.isSafeInteger(d.first_seen_height) ? "first seen in block " + fmtInt(d.first_seen_height) : "")}
    </div>
    ${card("Details", kv([
      ["Policy commitment", mono(isHash(d.commitment) ? d.commitment : DASH)],
      ["Unspent outputs", fmtInt(d.utxo_count)],
      ["Q-ID names owned", fmtInt(d.names)],
    ]))}
    ${card("Mining account", d.mining ? miningKv(d.mining) : html`<p class="ex-empty">No mining credits are waiting for this address.</p>`)}
    ${card("Unspent outputs", html`${utxos.state === "ok" ? table([{ t: "Output" }, { t: "Kind" }, { t: "Block" }, { t: "Value", num: 1 }], uRows, "No unspent outputs.") : failure(utxos, "unspent outputs")}${more(utxos)}`)}
    ${card("History", html`${hist.state === "ok" ? table([{ t: "Transaction" }, { t: "Block" }, { t: "Time" }, { t: "Received", num: 1 }, { t: "Sent", num: 1 }], hRows, "No transactions.") : failure(hist, "history")}${more(hist)}`,
      html`<span class="t-caption">newest first</span>`)}
    <p class="t-caption">Everything on this page is public and permanent. An address is not a person.</p>`, "Address " + a.slice(0, 14));
}

function miningKv(m) {
  return kv([
    ["Unpaid credits", qbq(m.unpaid)],
    ["Credited since block", Number.isSafeInteger(m.since) ? linkBlock(m.since) : DASH],
    ["Eligible for payout from block", Number.isSafeInteger(m.next_payout_height) ? fmtInt(m.next_payout_height) : DASH],
    m.estimated_share_ppm !== undefined ? ["Estimated share of recent work", fmtPpm(m.estimated_share_ppm)] : null,
    m.recent_shares !== undefined ? ["Recent shares", fmtInt(m.recent_shares)] : null,
    m.recent_blocks !== undefined ? ["Recent blocks found", fmtInt(m.recent_blocks)] : null,
    ["How to read this", html`<span class="muted">Eligibility is not a payment time. Eligible accounts are paid oldest first, at most 64 per block, and a payout matures 100 blocks later on mainnet.</span>`],
  ]);
}

/* ------------------------------------------------------------------ Q-ID name */

const NAME_STATE = {
  available: ["Available", "ok", "Nobody holds this name. It can be registered."],
  active: ["Active", "ok", "The name resolves to its target address."],
  grace: ["In grace", "warn", "The name has expired and no longer resolves. Only its owner can still renew it."],
  opening_soon: ["Opening soon", "info", "Q-ID registration has not opened on this network yet."],
};

async function name(n, t) {
  const b = bareName(n);
  if (!b) { show(html`${heading("Q-ID name")}${stateBox("invalid", "name. A name is 3 to 32 characters from a-z, 0-9 and single hyphens inside")}`, "Q-ID"); return; }
  show(html`${heading(html`${b}.q`)}${stateBox("loading", "the name")}`, b + ".q");
  const r = await get("/v1/name/" + b);
  if (t !== token) return;
  if (r.state !== "ok") { show(html`${heading(html`${b}.q`)}${failure(r, "name")}`, b + ".q"); return; }
  const d = r.data, st = NAME_STATE[d.state] || [String(d.state ?? "Unknown"), "", ""];
  const hist = await get("/v1/name/" + b + "/history");
  if (t !== token) return;
  const rows = hist.state === "ok" ? listOf(hist.data, "history").items.map((x) => [
    linkBlock(Number.isSafeInteger(x.height) ? x.height : null), OP[x.op] || String(x.op ?? DASH), linkTx(x.txid), linkAddr(x.owner, true), linkAddr(x.target, true),
  ]) : [];
  show(html`${heading(html`${b}.q`, "A Q-ID name: a consensus record that maps a readable name to an address.")}
    ${card("Record", kv([
      ["State", html`<span class="pill ${st[1]}">${st[0]}</span> <span class="muted">${st[2]}</span>`],
      d.owner ? ["Owner", linkAddr(d.owner)] : null,
      d.target ? ["Resolves to", linkAddr(d.target)] : null,
      Number.isSafeInteger(d.registered) ? ["Registered in block", linkBlock(d.registered)] : null,
      Number.isSafeInteger(d.expiry) ? ["Expires after block", fmtInt(d.expiry)] : null,
      d.outpoint ? ["Record outpoint", mono(outpointText(d.outpoint))] : null,
      d.fee_to_register !== undefined && d.fee_to_register !== null ? ["Fee to register", qbq(d.fee_to_register)] : null,
    ]))}
    ${card("History", hist.state === "ok"
      ? table([{ t: "Block" }, { t: "Operation" }, { t: "Transaction" }, { t: "Owner" }, { t: "Target" }], rows, "No operations recorded for this name.")
      : failure(hist, "history of a name"), html`<span class="t-caption">newest first</span>`)}`, b + ".q");
}

/* ------------------------------------------------------------------ rich list */

async function richlist(t) {
  const head = heading("Rich list: addresses, not people", "The largest balances by address. One person can hold many addresses, and one address can belong to many people, an exchange or a contract. This list says nothing about who owns what.");
  show(html`${head}${stateBox("loading", "the rich list")}`, "Rich list");
  const r = await get("/v1/richlist?limit=100");
  if (t !== token) return;
  if (r.state !== "ok") { show(html`${head}${failure(r, "the rich list")}`, "Rich list"); return; }
  const rows = listOf(r.data, "richlist").items.map((x) => [fmtInt(x.rank), linkAddr(x.address), qbq(x.balance), fmtPpm(x.share_ppm)]);
  show(html`${head}${card("Addresses by balance", table([{ t: "Rank", num: 1 }, { t: "Address" }, { t: "Balance", num: 1 }, { t: "Share of issued", num: 1 }], rows, "No address holds a balance yet."))}`, "Rich list");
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
  const head = heading("Distribution", "Where every issued QBQ is: in the reward pool, in unpaid mining credits, or in unspent outputs.");
  show(html`${head}${stateBox("loading", "supply figures")}`, "Distribution");
  const [s, d] = await Promise.all([get("/v1/supply"), get("/v1/distribution")]);
  if (t !== token) return;
  if (s.state !== "ok") { show(html`${head}${failure(s, "supply figures")}${card("Emission schedule", html`<div class="ex-chart-wide">${emissionChart(null)}</div>`)}`, "Distribution"); return; }
  const x = s.data;
  const issued = toBig(x.issued), pool = toBig(x.pool), unpaid = toBig(x.unpaid_credits), utxo = toBig(x.utxo_total);
  const holds = issued !== null && pool !== null && unpaid !== null && utxo !== null ? issued === pool + unpaid + utxo : null;
  const next = Number.isSafeInteger(x.next_halving_height) ? x.next_halving_height : null;
  const left = next !== null && Number.isSafeInteger(x.height) ? next - x.height : null;
  const bands = d.state === "ok" ? listOf(d.data, "bands").items.map((b) => [
    b.max === null || b.max === undefined ? html`${qbq(b.min)} and above` : html`${qbq(b.min)} to ${qbq(b.max)}`, fmtInt(b.addresses), qbq(b.total),
  ]) : [];
  show(html`${head}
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
      ? html`<span class="pill ok">Holds</span> issued = reward pool + unpaid credits + unspent outputs, to the qubit, at block ${fmtInt(x.height)}.`
      : html`<span class="pill bad">Does not hold</span> The figures this DNA reports do not add up. That is a fault to report, not a rounding matter.`}</p>`)}
    ${card("Balance bands", d.state === "ok" ? table([{ t: "Balance" }, { t: "Addresses", num: 1 }, { t: "Total held", num: 1 }], bands, "No address holds a balance yet.") : failure(d, "balance bands"),
      html`<span class="t-caption">addresses, not people</span>`)}
    ${card("Emission schedule", html`<div class="ex-chart-wide">${emissionChart(x.height)}</div><p class="t-caption">The schedule, not a forecast of time: 5 QBQ per block, halving every 2,100,000 blocks, until the subsidy reaches zero after block 60,900,000.</p>`)}`, "Distribution");
}

/* ------------------------------------------------------------------ mining statistics */

async function mining(t) {
  const head = heading("Mining statistics", "The last 24 hours as the DNA that serves this explorer recorded them.");
  show(html`${head}${stateBox("loading", "mining statistics")}`, "Mining statistics");
  const [st, sh, info] = await Promise.all([get("/v1/stats?range=24h"), get("/v1/shares"), get("/v1/info")]);
  if (t !== token) return;
  if (st.state !== "ok") { show(html`${head}${failure(st, "mining statistics")}`, "Mining statistics"); return; }
  const pts = listOf(st.data, "points").items;
  const series = (k) => pts.map((p) => ({ x: num(p.time), y: num(p[k]) })).filter((p) => p.x !== null && p.y !== null);
  const clock = (v) => new Date(v * 1000).toISOString().slice(11, 16) + " UTC";
  const chart = (title, k, fmt, tone) => html`<section class="glass ex-card"><div class="gk-card-head"><h3>${title}</h3></div>${lineChart(series(k), { label: title + ", last 24 hours", yFormat: fmt, xFormat: clock, tone })}</section>`;
  const i = info.state === "ok" ? info.data : null;
  const shares = sh.state === "ok" ? kv(Object.keys(sh.data).filter((k) => /^[a-z0-9_]{1,40}$/.test(k) && Number.isSafeInteger(sh.data[k])).slice(0, 12)
    .map((k) => [k.replace(/_/g, " "), /ppm$/.test(k) ? fmtPpm(sh.data[k]) : fmtInt(sh.data[k])])) : failure(sh, "share statistics");
  show(html`${head}
    ${i ? html`<div class="ex-stats glass">${stat("Network hashrate", fmtHashrate(i.hashrate), "estimate")}${stat("Difficulty", fmtDifficulty(i.difficulty))}
      ${stat("Average block time", num(i.block_time_avg) > 0 ? fmtDuration(i.block_time_avg) : DASH, "target 60 s")}${stat("Block subsidy", qbq(i.subsidy), "next halving at block " + fmtInt(nextHalvingHeight(Number.isSafeInteger(i.height) ? i.height + 1 : 1)))}</div>` : ""}
    <div class="grid cols-2">
      ${chart("Network hashrate", "hashrate", fmtHashrate, 1)}
      ${chart("Difficulty", "difficulty", (v) => Math.round(v).toLocaleString("en-US"), 3)}
      ${chart("Block time", "block_time", (v) => Math.round(v) + " s", 2)}
      ${chart("Shares per block", "shares", (v) => v.toLocaleString("en-US", { maximumFractionDigits: 1 }), 4)}
      ${chart("Payout addresses credited per block", "miners", (v) => v.toLocaleString("en-US", { maximumFractionDigits: 1 }), 5)}
    </div>
    ${card("Pending shares", shares)}
    <p class="t-caption">An address is where rewards are paid, not a person or a machine. Hashrate is an estimate from difficulty and block times.</p>`, "Mining statistics");
}

/* ------------------------------------------------------------------ DNA statistics */

const KIND_DNA = { full: "Full DNA", light: "Light DNA", archive: "Archive DNA", pruned: "Pruned DNA", seed: "Seed DNA", relay: "Relay DNA", unknown: "Unknown" };

async function dna(t) {
  const head = heading("DNA statistics", "DNA is what QUBIQOIN Network calls a node. These are the DNA one observer knows about; no observer sees the whole network. No IP address is shown anywhere.");
  show(html`${head}${stateBox("loading", "DNA statistics")}`, "DNA statistics");
  const [peers, map] = await Promise.all([get("/v1/peers"), get("/v1/netmap")]);
  if (t !== token) return;
  if (peers.state !== "ok" && map.state !== "ok") { show(html`${head}${failure(peers, "DNA statistics")}`, "DNA statistics"); return; }
  const nodes = map.state === "ok" ? listOf(map.data, "nodes").items : [];
  const count = (key, names) => {
    const m = new Map();
    nodes.forEach((n) => { const k = typeof n[key] === "string" ? (names ? n[key].toLowerCase() : n[key]) : "unknown"; m.set(k, (m.get(k) || 0) + 1); });
    return [...m.entries()].sort((a, b) => b[1] - a[1]).slice(0, 12).map(([k, v]) => [names && names[k] ? names[k] : k, fmtInt(v)]);
  };
  const pRows = peers.state === "ok" ? listOf(peers.data, "peers").items.map((p) => [
    mono(String(p.id ?? DASH)), p.direction === "inbound" || p.inbound === true ? "inbound" : p.direction === "outbound" || p.inbound === false ? "outbound" : DASH, fmtInt(p.height),
    html`<span class="ua">${String(p.user_agent ?? DASH).slice(0, 80)}</span>`, Array.isArray(p.capabilities) ? p.capabilities.map(String).join(", ").slice(0, 60) : DASH,
    p.connected_for !== undefined ? fmtDuration(p.connected_for) : p.connected_since !== undefined ? "since " + utc(p.connected_since) : DASH,
    p.latency_ms === undefined || num(p.latency_ms) === null ? DASH : fmtInt(Math.round(num(p.latency_ms))) + " ms",
  ]) : [];
  show(html`${head}
    ${map.state === "ok" ? html`<div class="grid cols-3">
      ${card("By kind", table([{ t: "Kind" }, { t: "DNA", num: 1 }], count("kind", KIND_DNA), "No DNA observed."))}
      ${card("By software version", table([{ t: "Version" }, { t: "DNA", num: 1 }], count("version"), "No DNA observed."))}
      ${card("By state", table([{ t: "State" }, { t: "DNA", num: 1 }], count("state"), "No DNA observed."))}</div>` : failure(map, "the observed DNA")}
    ${card("Peers of this DNA", peers.state === "ok"
      ? table([{ t: "Peer id" }, { t: "Direction" }, { t: "Height", num: 1 }, { t: "Software" }, { t: "Capabilities" }, { t: "Connected for", num: 1 }, { t: "Latency", num: 1 }], pRows, "This DNA has no peers right now.")
      : failure(peers, "peer list"), html`<span class="t-caption">ids are keyed hashes, not addresses</span>`)}
    <p><a class="btn btn-sm" href="/network/#map">Open the DNA Map</a></p>`, "DNA statistics");
}

/* ------------------------------------------------------------------ network security status */

const STATUS = {
  ok: ["No indicator past its threshold", "ok"], healthy: ["No indicator past its threshold", "ok"],
  attention: ["Attention: an indicator is past a warning threshold", "warn"],
  concentrated: ["Work is concentrated", "warn"], degraded: ["Degraded", "bad"], alert: ["Alert: an indicator is past an alert threshold", "bad"],
};

export function healthBody(h) {
  const st = STATUS[h.status] || [String(h.status ?? "Unknown").slice(0, 60), ""];
  const th = h.thresholds && typeof h.thresholds === "object" ? h.thresholds : {};
  const top1 = toBig(h.top1_share_ppm), top3 = toBig(h.top3_share_ppm);
  const concentrated = h.status === "concentrated" ||
    (top1 !== null && Number.isSafeInteger(th.top1_share_alert_ppm) && top1 >= BigInt(th.top1_share_alert_ppm)) ||
    (top3 !== null && Number.isSafeInteger(th.top3_share_alert_ppm) && top3 >= BigInt(th.top3_share_alert_ppm));
  const versions = h.versions && typeof h.versions === "object" ? Object.entries(h.versions).filter(([, v]) => Number.isSafeInteger(v)).slice(0, 12) : [];
  const seeds = Array.isArray(h.seeds) ? h.seeds.slice(0, 16) : h.seeds && typeof h.seeds === "object" ? Object.entries(h.seeds).slice(0, 16).map(([id, state]) => ({ id, state })) : [];
  const thRows = Object.keys(th).filter((k) => /^[a-z0-9_]{1,48}$/.test(k) && (Number.isSafeInteger(th[k]) || typeof th[k] === "number")).slice(0, 24)
    .map((k) => [k.replace(/_/g, " "), /ppm$/.test(k) ? fmtPpm(th[k]) : fmtInt(Math.round(th[k]))]);
  const change = toBig(h.hashrate_change_24h_ppm);
  return html`
    <div class="notice ${st[1] === "ok" ? "ok" : st[1] === "bad" ? "bad" : "warn"}" role="status"><div><b>${st[0]}.</b>
      ${concentrated ? " A large part of recent work is credited to very few payout addresses. That is expected right after launch and on small networks, and it means the network depends on few miners for now." : ""}
      This is a list of measured indicators and the published thresholds they are compared with. It is not a score, and it is one observer's view.</div></div>
    <div class="ex-stats glass">
      ${stat("Network hashrate", fmtHashrate(h.hashrate), change === null ? "" : "24 h change: " + (change > 0n ? "+" : "") + fmtPpm(change))}
      ${stat("Average block time", num(h.block_time_avg) > 0 ? fmtDuration(h.block_time_avg) : DASH, "target 60 s")}
      ${stat("Largest payout address", fmtPpm(h.top1_share_ppm), "share of credited work, last 720 blocks")}
      ${stat("Three largest together", fmtPpm(h.top3_share_ppm), "share of credited work, last 720 blocks")}
      ${stat("Reorganisations, 24 h", h.reorgs_24h ? fmtInt(h.reorgs_24h.count) : DASH, h.reorgs_24h ? "deepest: " + fmtInt(h.reorgs_24h.max_depth) + (h.reorgs_24h.max_depth === 1 ? " block" : " blocks") : "")}
      ${stat("DNA observed", fmtInt(h.nodes_observed), "by this observer")}
    </div>
    <div class="grid cols-3">
      ${card("Published thresholds", table([{ t: "Threshold" }, { t: "Value", num: 1 }], thRows, "This DNA published no thresholds."))}
      ${card("Software versions", table([{ t: "Version" }, { t: "DNA", num: 1 }], versions.map(([k, v]) => [String(k).slice(0, 48), fmtInt(v)]), "No versions reported."))}
      ${card("Seed DNA", table([{ t: "Seed" }, { t: "State" }], seeds.map((s) => [String(s.id ?? s.name ?? DASH).slice(0, 48), String(s.state ?? DASH).slice(0, 24)]), "No seed state reported."))}
    </div>
    <p class="t-caption">Payout addresses are not people or machines: one miner can use several addresses and one address can stand for many machines, so concentration by address is an indication, not a measurement of control.</p>`;
}

async function security(t) {
  const head = heading("Network security status", "Real indicators from one observer, each next to the threshold it is judged by. No percentage score.");
  show(html`${head}${stateBox("loading", "network health")}`, "Network security status");
  const r = await get("/v1/health");
  if (t !== token) return;
  if (r.state !== "ok") { show(html`${head}${failure(r, "network health")}`, "Network security status"); return; }
  show(html`${head}${healthBody(r.data)}`, "Network security status");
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
  show(html`${heading("Search")}<div class="state-box" role="status"><h3 class="t-h3">Nothing to search for</h3>
    <p>Enter a block height, a 64-character block hash or transaction id, an address (it starts with <code>qbq1</code>) or a Q-ID name such as <code>alex.q</code>.</p></div>`, "Search");
}

const ROUTES = { richlist, distribution, mining, dna, security };

function run() {
  const parts = location.hash.replace(/^#\/?/, "").split("/");
  let arg = parts[1] || "";
  try { arg = decodeURIComponent(arg); } catch (e) { arg = ""; }
  const t = ++token;
  const key = parts[0] || "home";
  if (tabs) tabs.querySelectorAll("a").forEach((a) => {
    if (a.getAttribute("data-route") === key) a.setAttribute("aria-current", "page"); else a.removeAttribute("aria-current");
  });
  if (key === "block") block(/^\d+$/.test(arg) ? arg : arg.toLowerCase(), t);
  else if (key === "tx") tx(arg.toLowerCase(), t);
  else if (key === "address") address(arg.toLowerCase(), t);
  else if (key === "name") name(arg, t);
  else if (ROUTES[key]) ROUTES[key](t);
  else home(t);
}

if (view) {
  window.addEventListener("hashchange", () => { run(); const h = document.getElementById("exTitle"); if (h && location.hash.length > 2) view.scrollIntoView({ block: "start" }); });
  const form = document.getElementById("exSearch");
  if (form) form.addEventListener("submit", (e) => { e.preventDefault(); search(document.getElementById("exQ").value); });
  view.addEventListener("click", (e) => { if (e.target.closest && e.target.closest('[data-act="retry"]')) { resume(); run(); } });
  const q0 = new URLSearchParams(location.search).get("q");
  if (q0) {
    const box = document.getElementById("exQ");
    if (box) box.value = q0.slice(0, 200);
    history.replaceState(null, "", location.pathname + location.hash);
    search(q0.slice(0, 200));
  } else run();
  setInterval(() => { if (!document.hidden && (!location.hash || location.hash === "#/" || location.hash === "#")) home(++token, true); }, 30000);
}
