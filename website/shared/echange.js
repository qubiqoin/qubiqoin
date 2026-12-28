// Two separate public feeds. No signing, order entry or wallet connection.
import { config, get, html, setHTML, isHash, fmtQBQ, fmtBTC, shortHash, utc } from "./api.js";
import { readArchive } from "./market-window.js";
import { readLockedBook, unitPrice } from "./locked-book.js";
import { activeWallets } from "./active-wallets.js";
import { createExchangeTerminal } from "./exchange-terminal.js";

const $ = id => document.getElementById(id);
const set = (id,text) => { $(id).textContent = text; };
const now = () => Math.floor(Date.now()/1000);
const dialog = $("market-details");
let records = null, newest = 0, page = 0, filter = "all", busy = false, lastRender = "";
const size = 8;
const state = r => r.state === "cancelled" ? "Cancelled" : r.expires <= now() || r.state === "expired" ? "Expired" : "Archived";

let nextTransition = Infinity;
function render() {
  nextTransition = Infinity;
  const at = now();
  for (const r of records || []) {
    if (r.state !== "cancelled" && r.expires > at) nextTransition = Math.min(nextTransition,r.expires);
    nextTransition = Math.min(nextTransition,r.expires + 86400);
  }
  const q = $("request-search").value.trim().toLowerCase();
  const matches = (records || []).filter(r => (filter === "all" || state(r).toLowerCase() === filter) && r.id.includes(q));
  const pages = Math.max(1,Math.ceil(matches.length/size));
  page = Math.min(pages-1,Math.max(0,page));
  set("archive-count",records ? matches.length + " of " + records.length : "—");
  $("archive-pager").hidden = pages <= 1;
  $("previous").disabled = page === 0;
  $("next").disabled = page+1 >= pages;
  set("archive-page",(page+1)+" / "+pages);
  const rows = matches.slice(page*size,(page+1)*size);
  // Keep focus on unchanged rows when polling.
  const key = JSON.stringify(rows.map(r => [r.id,r.updated,state(r)])) + !!records;
  if (key === lastRender) return;
  lastRender = key;
  if (!rows.length) return set("activity",records ? "No records match this view." : "Archive unavailable.");
  setHTML($("activity"),html`${rows.map(r => html`
    <a class="archive-entry" href="#${r.id}">
      <code>${shortHash(r.id)}</code><span>${utc(r.updated).slice(0,16)}</span>
      <b data-status="${state(r)}">${state(r)}</b>
    </a>`)}`);
}

function details() {
  const id = location.hash.slice(1);
  const row = records?.find(r => r.id === id);
  if (!isHash(id) || !row) {
    if (dialog.open) dialog.close();
    if (records) {
      $("market-warning").hidden = !isHash(id);
      if (isHash(id)) set("market-warning","This ID is outside the current archive. Check the ID and original expiry.");
    }
    return;
  }
  $("market-warning").hidden = true;
  set("detail-title","Previous request to " + row.side + " QBQ");
  set("detail-state",state(row) + " · No deposit. This record cannot be traded.");
  const field = (k,v) => html`<div><dt>${k}</dt><dd>${v}</dd></div>`;
  setHTML($("detail-content"), html`<dl>
    <div><dt>Request ID</dt><dd id="selected-id">${row.id}</dd></div>
    ${field("Original amount", fmtQBQ(row.qbq_qubits)+" QBQ")}
    ${field("Original total",fmtBTC(row.btc_sats)+" BTC")}
    ${field("Created",utc(row.created))}${field("Updated",utc(row.updated))}
    ${field("Expiry",utc(row.expires))}${field("Maker ID",row.maker)}
    ${row.taker ? field("Taker ID",row.taker) : ""}
  </dl>`);
  $("request-proof").href = config.api + "/v1/market/" + id;
  $("proof-row").hidden = false;
  if (!dialog.open) {
    set("copy-result","");
    dialog.showModal();
  }
}
dialog.addEventListener("close", () => {
  if (isHash(location.hash.slice(1))) history.replaceState(null,"",location.pathname+location.search);
  $("detail-content").replaceChildren();
  $("request-proof").removeAttribute("href");
});
$("detail-close").addEventListener("click", () => dialog.close());
async function copyEntry(link) {
  const id = $("selected-id").textContent;
  if (!isHash(id)) return;
  const text = link ? config.sites.com + "/exchange/#" + id : id;
  try {
    await navigator.clipboard.writeText(text);
    if (dialog.open && $("selected-id").textContent === id) set("copy-result", link ? "Link copied." : "ID copied.");
  } catch {
    if (!dialog.open || $("selected-id")?.textContent !== id) return;
    if (link) return set("copy-result", "Copy the link from your address bar.");
    const range = document.createRange();
    range.selectNodeContents($("selected-id"));
    const selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
    set("copy-result", "ID selected. Use your device’s Copy command.");
  }
}
$("copy-market-id").addEventListener("click", () => copyEntry(false));
$("market-link").addEventListener("click", () => copyEntry(true));
function followAnchor() {
  const id = location.hash.slice(1);
  if (["requests-title","activity","request-history"].includes(id) || isHash(id)) $("request-history").open = true;
  if (id === "recovery") $("recovery").open = true;
  details();
}
window.addEventListener("hashchange",followAnchor);
followAnchor();
document.querySelector(".archive-jump").addEventListener("click",()=>{ $("request-history").open=true; });
$("request-search").addEventListener("input",()=>{page=0;render();});
for (const button of document.querySelectorAll(".archive-card [data-filter]")) {
  button.addEventListener("click",()=>{
    for(const tab of button.parentNode.querySelectorAll("button")) tab.setAttribute("aria-pressed",String(tab===button));
    filter=button.dataset.filter;
    page=0;
    render();
  });
}
$("previous").addEventListener("click",()=>{ page--; render(); });
$("next").addEventListener("click",()=>{ page++; render(); });

function unavailable() {
  records=null;
  fx=null;
  drawTerminal();
  set("market-signal","Unavailable");
  $("market-signal").dataset.mode="offline";
  set("market-time","Retrying every 15 seconds");
  set("market-warning","No recent cancellation archive could be verified. Try refreshing.");
  $("market-warning").hidden=false;
  render();
  details();
}
async function refresh() {
  if (busy) return;
  busy=true;
  $("market-refresh").disabled=true;
  try {
    const result=await get("/v1/market",{maxAge:0});
    const next=result.state==="ok" && readArchive(result.data);
    if (!next || result.data.time<newest) return unavailable();
    newest=result.data.time;
    records=next;
    fx=validatedFx(result.data.fx, newest);
    drawTerminal();
    set("market-signal","Archive online");
    $("market-signal").dataset.mode="online";
    set("market-time",utc(newest));
    render();
    details();
  } catch {
    unavailable();
  } finally {
    busy=false;
    $("market-refresh").disabled=quoteBusy;
  }
}
// A separate refresh cycle keeps archive lookups and cancellations available
// even when the quote endpoint is offline, absent or returns unsafe data.
let quoteBusy = false, lastQuoteTime = 0, book = null;
let fx = null, inspected = null;
const quoteDialog = $("locked-details");
const rulesLink = document.createElement("a");
rulesLink.href="#pricing";
rulesLink.textContent="Why trading is unavailable";
const terminal = createExchangeTerminal({
  onInspect:inspectQuote, onRefresh:refreshBook,
  downloadLink:rulesLink
});
$("quotes").append(terminal.root);
$("locked-close").addEventListener("click", () => quoteDialog.close());
quoteDialog.addEventListener("close", () => {
  if (quoteDialog.open) return;
  inspected = null;
  $("locked-proof").open = false;
  $("locked-explorer").hidden = true;
  $("locked-explorer").removeAttribute("href");
  $("locked-identifiers").replaceChildren();
  $("locked-content").replaceChildren();
  set("locked-warning","");
});

// The only information shared across the two feeds is a separate BTC conversion.
// An archive record must never set a chart price or enter the quote book.
function validatedFx(raw, snapshotTime) {
  if (raw?.version !== 1 || raw.pair !== "BTC/USD" ||
      !Number.isSafeInteger(raw.cents) || raw.cents < 1 || raw.cents >= 100000000000 ||
      !Number.isSafeInteger(raw.at) || raw.at > Math.min(now(),snapshotTime) ||
      now()-raw.at >= 120 || !Array.isArray(raw.sources) ||
      raw.sources.length < 2 || raw.sources.length > 3 ||
      new Set(raw.sources).size !== raw.sources.length ||
      !raw.sources.every(source => ["bitstamp","gemini","kraken"].includes(source))) return null;
  return raw;
}

function currentBook() {
  const at = now();
  return book && at < book.invalidateAt && book.time <= at + 15 ? book : null;
}
function currentQuote(id) {
  const current = currentBook();
  return current?.ready && (current.buy.find(r => r.id === id) || current.sell.find(r => r.id === id));
}

function inspectQuote(row) {
  const q = currentQuote(row.id);
  if (!q) {
    if (quoteDialog.open) quoteDialog.close();
    return;
  }
  inspected = q.id;
  const bid = q.side === "buy";
  const qbq = fmtQBQ(q.qbq_qubits)+" QBQ", btc = fmtBTC(q.btc_sats)+" BTC";
  set("locked-detail-title", bid ? "Buyer’s quote" : "Seller’s quote");
  set("locked-warning", bid
    ? "You cannot sell into this bid. Sending or locking QBQ will not give you the buyer’s Bitcoin."
    : "You cannot buy from this seller. Sending or locking Bitcoin will not give you the seller’s QBQ.");
  const field = (label,value) => html`<div><dt>${label}</dt><dd>${value}</dd></div>`;
  setHTML($("locked-content"),html`<dl>
    ${field(bid ? "Buyer locked" : "Seller locked",bid ? btc : qbq)}
    ${field("Asking for",bid ? qbq : btc)}
    ${field("Price per QBQ",unitPrice(q)+" BTC")}
    ${field("Quote expires",utc(q.expires))}
    ${field("Lock time",utc(q.unlock))}
    ${field("Deposit",q.confirmations+" confirmations")}
  </dl>`);
  // Keep the disclosure and its focus intact while the live book refreshes.
  setHTML($("locked-identifiers"),html`<dl>
    ${field("Last check",utc(q.checked_at))}
    ${field(bid ? "Bitcoin transaction" : "QBQ transaction",q.txid)}
    ${field("Output index",q.vout)}
    ${field("Quote ID",q.id)}
    ${field(bid ? "Bitcoin public key" : "QBQ key ID",q.owner)}
  </dl>`);
  const link = $("locked-explorer");
  link.hidden = bid;
  if (bid) link.removeAttribute("href");
  else link.href = "/explorer/#/tx/"+q.txid;
  if (!quoteDialog.open) quoteDialog.showModal();
}

function drawTerminal() {
  const current = currentBook();
  const ready = !!current?.ready;
  terminal.update({
    rows:ready ? [...current.buy,...current.sell] : [],
    ready, time:current?.time ?? now(), fxCents:validatedFx(fx,newest)?.cents ?? null,
    btcReady:current?.btcReady ?? false, qbqReady:current?.qbqReady ?? false,
    busy:quoteBusy
  });
  if (quoteDialog.open && inspected) inspectQuote({id:inspected});
}

function drawActiveWallets() {
  const active = activeWallets(currentBook(), now());
  for (const [side, unit, format] of [["buyers","BTC",fmtBTC], ["sellers","QBQ",fmtQBQ]]) {
    const list = $(side + "-list");
    const group = active?.[side];
    set(side + "-total", group ? group.keys + (group.keys === 1 ? " key" : " keys") +
      " · " + format(group.total) + " " + unit + " locked" : "Unavailable");
    if (!group?.keys) {
      setHTML(list, html`<p>${group ? "No open quotes." : "Waiting for deposit checks."}</p>`);
      continue;
    }
    setHTML(list, html`<table aria-labelledby="${side}-title">
      <thead><tr><th scope="col">Rank</th><th scope="col">Public key</th>
        <th scope="col">Quotes</th><th scope="col">Locked · ${unit}</th></tr></thead>
      <tbody>${group.leaders.map(row => html`<tr>
        <td><span>${row.rank}</span></td><th scope="row">${row.label}</th>
        <td>${row.count}</td><td>${format(row.amount)}</td>
      </tr>`)}</tbody></table>`);
  }
}

function showBook(snapshot) {
  book = snapshot;
  const ready = book?.ready;
  const state = book?.qbqReady ? "Bitcoin unavailable" : book?.btcReady ? "QBQ unavailable" : "Quotes unavailable";
  set("locked-signal", ready ? "Quote feed live" : state);
  $("locked-signal").dataset.mode = ready ? "online" : "offline";
  set("locked-time", book ? utc(book.time) : "Retrying every 15 seconds");
  drawActiveWallets();
  drawTerminal();
}

function expireBook() {
  if (fx && !validatedFx(fx,newest)) {
    fx = null;
    drawTerminal();
  }
  if (book && !currentBook()) showBook(null);
}
async function refreshBook() {
  expireBook();
  if (quoteBusy) return;
  quoteBusy = true;
  $("market-refresh").disabled=true;
  let next = null;
  try {
    const result = await get("/v1/market/locked", { maxAge:0 });
    next = result.state === "ok" ? readLockedBook(result.data, now(), lastQuoteTime) : null;
    if (next) lastQuoteTime = next.time;
  } catch {
    next = null;
  } finally {
    quoteBusy = false;
    $("market-refresh").disabled=busy;
    showBook(next);
  }
}
function refreshAll() {
  refresh();
  refreshBook();
}
$("market-refresh").addEventListener("click",refreshAll);
document.addEventListener("visibilitychange",()=>{ if(!document.hidden)refreshAll(); });
window.addEventListener("pageshow",event=>{ if(event.persisted)refreshAll(); });
setInterval(()=>{ if(!document.hidden)refreshAll(); },15000);
setInterval(()=>{
  expireBook();
  if (records && (now()-newest>=90 || newest>now()+15)) unavailable();
  else if (records && now()>=nextTransition) {
    records = records.filter(r => now() < r.expires + 86400);
    render();
    details();
  }
},1000);
refreshAll();

// UTC arithmetic avoids DST shifts. This timeline is independent of all signing paths.
const start = document.getElementById("listedAt");
start.value = new Date().toISOString().slice(0, 16);
function timeline() {
  const at = start.valueAsNumber;
  for (const stamp of document.querySelectorAll("time[data-duration]")) {
    if (!Number.isFinite(at) || !start.validity.valid) {
      stamp.textContent = "Choose a valid listing time";
      stamp.removeAttribute("datetime");
      continue;
    }
    const hours = Number(stamp.dataset.duration);
    stamp.dateTime = new Date(at + hours * 3600000).toISOString();
    const delta = stamp.dataset.phase || (hours === 18 ? "Hour 18" : "Day " + hours / 24);
    stamp.textContent = delta + " · " + stamp.dateTime.slice(0, 16).replace("T", " ") + " UTC";
  }
}
start.addEventListener("input", timeline);
timeline();
