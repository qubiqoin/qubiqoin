// Resolve fragment IDs from the public feed. Only the explicit signature
// link visits a per-request URL. The site has no wallet or signing access.
import { config, get, html, setHTML, isHash, fmtInt, fmtQBQ, fmtBTC, shortHash, utc } from "./api.js";
import { readFx, dollarEstimate, rawAmount, targetAmount, unsignedDraft, requestedTotal, usdSats, usdMax } from "./market-quote.js";
import { createMarketChart } from "./exchange-chart.js";

import { bitcoinRate, percentOf, splitLots, availability, usdToBitcoin, bitcoinToUsd } from "./order-tools.js";

const $ = id => document.getElementById(id);
const now = () => Math.floor(Date.now() / 1000);
const STALE = 90, INTERVAL = 15, PAGE = 6;
const panels = ["requests", "book", "fills", "activity"];
const states = ["open", "matched", "cancelled", "expired"];
const filters = { requests: "all", book: "all", activity: "all" };
const pages = { requests: 0, book: 0, fills: 0, activity: 0 };
const dialog = $("market-details");
const chart = createMarketChart();
$("market-chart").append(chart.root);
let snapshot = null, records = new Map(), fetching = false, nextPoll = 0;
let changeAt = Infinity, lastDetail = "", selected = null;
const set = (id, value) => {
  const el = $(id);
  if (el.textContent !== String(value)) el.textContent = value;
};
const validTime = value => Number.isSafeInteger(value) && value >= 500000000 && value <= 4102444800;
const units = (value, minimum) => Number.isSafeInteger(value) && value >= minimum && value <= 21000000 * 100000000;
const capital = s => s[0].toUpperCase() + s.slice(1);

function parseFeed(data) {
  if (data?.version !== 1 || data.network !== "mainnet" || data.pair !== "QBQ/BTC" ||
      data.settlement !== false || !validTime(data.time)) throw Error("feed");
  const price = data.price;
  if (price !== null && (!Number.isFinite(price?.satsPerQbq) || price.satsPerQbq <= 0 || price.satsPerQbq > 2.1e23 ||
      !Number.isFinite(price.confidence) || price.confidence < 0 || price.confidence > 100)) throw Error("price");

  function read(rows, kind) {
    if (!Array.isArray(rows) || rows.length > 1024) throw Error("list");
    const found = new Set();
    return rows.map(r => {
      if (!isHash(r?.id) || found.has(r.id) || !isHash(r.maker) ||
          !units(r.qbq_qubits, 100000) || !units(r.btc_sats, 2000)) throw Error("row");
      found.add(r.id);
      const { id, maker, taker, qbq_qubits, btc_sats } = r;
      const row = { kind, id, maker, taker, amount: BigInt(qbq_qubits), sats: BigInt(btc_sats) };
      if (kind === "Fill") {
        if (!isHash(taker) || taker === maker || !validTime(r.at) || r.at > data.time) throw Error("fill");
        return { ...row, at: r.at };
      }
      if ((taker !== null && (!isHash(taker) || taker === maker)) || !["buy", "sell"].includes(r.side) ||
          (r.state === "open" && taker !== null) || (r.state === "matched" && taker === null) ||
          !states.includes(r.state) || !validTime(r.created) || !validTime(r.expires) ||
          !validTime(r.updated) || r.expires <= r.created || r.updated + STALE < r.created) throw Error("offer");
      if (kind === "Request" && (r.expires-r.created < 600 || r.expires-r.created > 30*86400)) throw Error("lifetime");
      return { ...row, side: r.side, created: r.created, updated: r.updated, expires: r.expires, state: r.state, maker_online_until:r.maker_online_until };
    });
  }
  const feed = {
    time: data.time, price, fx:readFx(data.fx), history:data.history,
    requests: read(data.requests, "Request"), book: read(data.orders, "Order"),
    fills: read(data.trades, "Fill"), activity: read(data.activity, "Request")
  };
  const ids = new Map();
  for (const row of [...feed.requests, ...feed.activity, ...feed.book, ...feed.fills]) {
    const previous = ids.get(row.id);
    if (previous && Object.keys(row).some(k => previous[k] !== row[k])) throw Error("conflicting entries");
    ids.set(row.id, row);
  }
  return feed;
}

const fx = () => snapshot && Math.abs(now()-snapshot.time) < STALE ? readFx(snapshot.fx) : null;
const estimate = (sats, denominator) => dollarEstimate(fx(), sats, denominator);

// Ratios may repeat. Never round an actual payment or sort by a displayed quote.
const quote = r => bitcoinRate(r.sats,r.amount);
const presence = r => availability(r,snapshot?.time);
const online = $("online-only");
const visibleMaker = r => !online.checked || presence(r)==="Online";
const selectable = r => online.checked ? presence(r)==="Online" : presence(r)!=="Offline";
online.addEventListener("change",()=>{
  pages.requests=0;
  sizeBasis=null;
  render();
});
function compare(a, b) {
  if (a.side !== b.side) return a.side === "buy" ? -1 : 1;
  const delta = a.sats * b.amount - b.sats * a.amount;
  if (!delta) return a.created - b.created;
  return (delta < 0n ? -1 : 1) * (a.side === "buy" ? -1 : 1);
}
// Only compare public rows already in memory. Amounts and ratios stay in
// integer base units even when two displayed rates look the same.
function spread(bid, ask) {
  if (!bid || !ask) return "—";
  const delta = ask.sats * bid.amount - bid.sats * ask.amount;
  return (delta < 0n ? "−" : "") + quote({
    sats: delta < 0n ? -delta : delta, amount: bid.amount * ask.amount
  });
}

// Drafts are plain text and never use API requests or deeplinks. The desktop
// imports only the two exact totals, side and lifetime into an unsigned form.
const tradeAmount = $("draft-amount"), tradeBtc = $("draft-btc"), ttl = $("draft-expiry");
const draftHelp = $("draft-status").textContent;
let maker = "buy";
function showMode(trade) {
  $("draft-panel").hidden = !trade;
  $("swap-panel").hidden = trade;
  $("trade-mode").setAttribute("aria-pressed", String(trade));
  $("swap-mode").setAttribute("aria-pressed", String(!trade));
  if (!trade) previewSwap();
}
$("trade-mode").addEventListener("click", () => showMode(true));
$("swap-mode").addEventListener("click", () => showMode(false));
function opposingRate() {
  if (!snapshot || Math.abs(now() - snapshot.time) >= STALE) return null;
  const at = Math.max(now(), snapshot.time);
  return snapshot.requests.filter(r => selectable(r) && r.side !== maker && r.state === "open" && r.expires > at).sort(compare)[0];
}
const lots = $("draft-lots"), budget = $("draft-budget");
const sizing = document.querySelectorAll("[data-size]");
const tradeUsd = $("draft-usd"), draftMax = $("draft-max");
let inUSD = false, enteredUSD = false, lockedRate = null, sizeBasis = null, conversionExpiry = Infinity;

// The BTC field holds the exact draft even when displaying rounded dollars.
// Only a new USD entry or an explicit request can convert dollars back to BTC.
function reflectUSD() {
  enteredUSD = false;
  lockedRate = fx();
  tradeUsd.value = bitcoinToUsd(Number(targetAmount(tradeBtc.value.trim())), lockedRate?.cents);
}
function convertUSD() {
  const rate=fx();
  if (!inUSD || !rate) return;
  enteredUSD=true;
  lockedRate=rate;
  const n = usdToBitcoin(tradeUsd.value, lockedRate.cents);
  tradeBtc.value = n ? rawAmount(BigInt(n)) : "";
  sizeBasis = null;
  updateDraft(true);
}
tradeUsd.addEventListener("input",convertUSD);
$("draft-requote").addEventListener("click",()=>{
  if(enteredUSD) return convertUSD();
  if(fx()){reflectUSD();updateDraft(true);}
});
for (const unit of ["btc","usd"]) $("draft-unit-"+unit).addEventListener("click",()=>{
  if (inUSD === (unit==="usd") || (unit==="usd" && !fx())) return;
  inUSD = unit==="usd";
  if (inUSD) reflectUSD();
  updateDraft(true);
});
function syncRange(prefix, amount, total) {
  const range = $(prefix+"-percent");
  const pct = amount && total ? Math.min(100,Number((amount*100n+total/2n)/total)) : 0;
  range.disabled = !total;
  range.value = String(pct);
  range.setAttribute("aria-valuetext",pct+"%");
  range.style.setProperty("--qx-fill",pct+"%");
  set(prefix+"-percent-label",pct+"%");
}
function draft() {
  if (inUSD && (!fx() || !readFx(lockedRate))) return null;
  const data=unsignedDraft(maker, tradeAmount.value.trim(), tradeBtc.value.trim(), ttl.value);
  if(!data || maker!=="sell" || lots.value==="1")return data;
  if(!splitLots(Number(data.amount),Number(data.sats),Number(lots.value)))return null;
  return {...data,text:data.text+" x"+lots.value};
}
// Compare exact payment units before splitting lots or rounding the USD
// display. Keep the original price available for resizing an oversized draft.
function budgetError() {
  if (!budget.value) return "";
  const buy = maker === "buy", unit = buy ? "BTC" : "QBQ";
  const limit = targetAmount(budget.value.trim());
  if (!limit) return "Enter a positive " + unit + " budget up to 21,000,000 with at most 8 decimals, or clear the field.";
  const payment = targetAmount((buy ? tradeBtc : tradeAmount).value.trim());
  return payment && payment > limit
    ? "Over budget by " + rawAmount(payment - limit) + " " + unit + ". Reduce the amount or adjust your limit."
    : "";
}
const copyableDraft = () => budgetError() ? null : draft();
function refreshSizes(){
  const total=targetAmount(budget.value.trim());
  const usable = inUSD && !fx() ? null : total;
  draftMax.disabled = !usable;
  for(const btn of sizing)btn.disabled=!percentOf(Number(usable),Number(btn.dataset.size));
  syncRange("draft",targetAmount((maker==="buy"?tradeBtc:tradeAmount).value.trim()),usable);
}
budget.addEventListener("input",()=>{sizeBasis=null;updateDraft(true);});
function applySize(percent){
  if (draftMax.disabled || (inUSD && !fx())) return;
  const n=percentOf(Number(targetAmount(budget.value.trim())),percent);
  // Keep the original ratio across a drag, even through zero or below minimum.
  sizeBasis ??= draft() || opposingRate();
  const buy=maker==="buy", row=sizeBasis;
  (buy?tradeBtc:tradeAmount).value=n?rawAmount(BigInt(n)):"";
  const other=buy?tradeAmount:tradeBtc;
  if(row)other.value="";
  if(row && n){
    const divisor=buy?row.sats:row.amount;
    const value=(BigInt(n)*(buy?row.amount:row.sats)+divisor-1n)/divisor;
    if(value<=2100000000000000n)other.value=rawAmount(value);
  }
  if(inUSD)reflectUSD();
  updateDraft(true);
}
for(const btn of sizing)btn.addEventListener("click",()=>applySize(Number(btn.dataset.size)));
draftMax.addEventListener("click",()=>applySize(100));
$("draft-percent").addEventListener("input",e=>applySize(e.target.valueAsNumber));
lots.addEventListener("change",()=>updateDraft(true));
function budgetControls(){
  const buy=maker==="buy", currency=buy?"BTC":"QBQ", payment=$(buy?"btc-entry":"qbq-entry");
  $("lots-field").hidden=buy;
  if(draftMax.parentElement!==payment)payment.insertBefore(draftMax,payment.querySelector("span,.market-tabs"));
  set("budget-label","You pay · "+currency+" budget");
  set("budget-unit",currency);
  set("qbq-flow",buy?"You receive":"You pay");
  set("btc-flow",buy?"You pay":"You receive");
  draftMax.title="Use my full "+currency+" budget";
  draftMax.setAttribute("aria-label",draftMax.title);
  refreshSizes();
}
function updateDraft(edited = false) {
  budgetControls();
  if (inUSD && !tradeUsd.value && !tradeBtc.value) lockedRate=fx();
  const live=fx(), rate=inUSD ? live && readFx(lockedRate) : live;
  const exact=targetAmount(tradeBtc.value.trim());
  conversionExpiry=inUSD && rate ? rate.at+120 : Infinity;
  tradeBtc.hidden=inUSD;
  tradeUsd.hidden=!inUSD;
  tradeUsd.readOnly=!live;
  $("draft-unit-usd").disabled=!live;
  $("draft-unit-usd").title=live?"Enter a dollar amount":"Waiting for a fresh BTC/USD quote";
  $("draft-unit-usd").setAttribute("aria-pressed",String(inUSD));
  $("draft-unit-btc").setAttribute("aria-pressed",String(!inUSD));
  $("draft-total-label").htmlFor=inUSD?"draft-usd":"draft-btc";
  set("draft-total-label",inUSD?"Total USD":"Total BTC");
  $("conversion-line").hidden=!inUSD;
  $("draft-requote").hidden=!inUSD || !live || !!rate || !tradeUsd.value;
  tradeUsd.setAttribute("aria-invalid",String(!!tradeUsd.value&&!exact));
  set("draft-conversion", !rate ? "Quote expired. Switch to BTC to review the exact total." :
    tradeUsd.value && !exact ? "Enter a positive USD amount with up to two decimals." :
    (exact?fmtBTC(exact)+" BTC at ":"")+dollarEstimate(rate,100000000n)+" / BTC");
  const data = draft(), best = opposingRate(), error = budgetError();
  set("budget-error", error);
  $("budget-error").hidden = !error;
  budget.setAttribute("aria-invalid", String(!!error));
  if (edited || error || (inUSD && !rate)) {
    $("draft-text").hidden = true;
    set("draft-text", "");
    set("draft-status", draftHelp);
  }
  set("draft-until", "If reviewed now · " + new Date((now()+Number(ttl.value)*3600)*1000).toISOString().slice(0,16).replace("T"," ") + " UTC");
  $("draft-copy").disabled = !data || !!error;
  $("draft-best").disabled = !best || (inUSD && !live);
  $("draft-best").title = best ? "Copy " + quote(best,true) + " BTC / QBQ once" : "No opposite requests available";
  set("draft-best", maker === "buy" ? "Use best ask" : "Use best bid");
  set("draft-rate", data ? rate?dollarEstimate(rate,data.sats,data.amount):quote(data)+" BTC" : "—");
  set("draft-value", inUSD && !rate ? "A fresh quote is required for USD conversion." : data ? rate ? quote(data) + " BTC per QBQ · ≈ " + dollarEstimate(rate,data.sats) + " total"
    : "Exact amounts in QBQ and BTC." : "Each request needs at least 0.001 QBQ and 0.00002000 BTC.");
}
const sides = document.querySelectorAll(".qx-draft [data-maker]");
for (const b of sides) b.addEventListener("click", () => {
  if(maker!==b.dataset.maker){budget.value="";lots.value="1";sizeBasis=null;}
  maker = b.dataset.maker;
  for (const other of sides) other.setAttribute("aria-pressed", String(b === other));
  updateDraft(true);
});
for (const input of [tradeAmount, tradeBtc, ttl]) input.addEventListener("input", () => {
  sizeBasis=null;
  updateDraft(true);
});
$("draft-best").addEventListener("click", () => {
  const row = opposingRate();
  if (!row) { updateDraft(); return; }
  const value = tradeAmount.value.trim();
  const total = targetAmount(tradeBtc.value.trim());
  if (!value && total) {
    // Preserve the BTC budget, including the exact conversion of a USD entry.
    const quantity = (total * row.amount + (maker === "buy" ? row.sats - 1n : 0n)) / row.sats;
    if (quantity < 100000n || quantity > 2100000000000000n)
      return set("draft-status", "This rate gives a quantity outside the allowed QBQ range.");
    tradeAmount.value = rawAmount(quantity);
    sizeBasis = row;
    updateDraft(true);
    return;
  }
  if (!value && (inUSD ? tradeUsd : tradeBtc).value.trim())
    return set("draft-status", "Check your total before using this rate.");
  const qty = value ? targetAmount(value) : row.amount;
  if (!qty || qty < 100000n) return set("draft-status", "Check Total QBQ before using this rate.");
  const sats = requestedTotal(maker, qty, row);
  if (!sats) return set("draft-status", "This rate gives a BTC total outside the allowed range.");
  tradeAmount.value = rawAmount(qty);
  tradeBtc.value = rawAmount(sats);
  sizeBasis=null;
  if(inUSD)reflectUSD();
  updateDraft(true);
});
$("draft-copy").addEventListener("click", async () => {
  const data = copyableDraft();
  if (!data) return updateDraft(true);
  try {
    await navigator.clipboard.writeText(data.text);
    if (data.text === copyableDraft()?.text) set("draft-status", "Copied. " + draftHelp);
  } catch {
    if (data.text !== copyableDraft()?.text) return;
    const node = $("draft-text"), range = document.createRange();
    node.hidden = false;
    set("draft-text", data.text);
    range.selectNodeContents(node);
    const selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
    set("draft-status", "Copy the selected text. " + draftHelp);
  }
});

// Ascending size, best unit price first for duplicate sizes. For each
// optional first request, sweep the remaining two with monotone pointers.
// At most 1,024 rows. No cubic search and no partial requests.
function bundle(rows, target, key, buying) {
  const other = key === "amount" ? "sats" : "amount";
  const lowerCost = buying === (key === "amount");
  const sorted = rows.slice().sort((a, b) =>
    a[key] === b[key] ? compare(a, b) : a[key] < b[key] ? -1 : 1);
  const exact = sorted.find(r => r[key] === target);
  if (exact) return { chosen: [exact], above: null };
  const above = sorted.find(r => r[key] > target);
  const n = above ? sorted.indexOf(above) : sorted.length;
  if (!n) return { chosen: [], above };

  const first = [];
  for (let i = 0; i < n; i++) first[i] = i && sorted[i - 1][key] === sorted[i][key] ? first[i - 1] : i;
  const single = sorted[first[n - 1]];
  let best = single[key], cost = single[other], chosen = [single];
  for (let i = -1; i < n - 2; i++) {
    const base = i < 0 ? 0n : sorted[i][key];
    if (base + sorted[i + 1][key] + sorted[i + 2][key] > target) break;
    let right = n - 1;
    for (let j = i + 1; j < right; j++) {
      const part = base + sorted[j][key];
      while (j < right && part + sorted[right][key] > target) right--;
      if (j === right) break;
      const total = part + sorted[right][key];
      if (total < best) continue;
      // Use the best distinct row of this size, even when sizes repeat.
      const k = Math.max(j + 1, first[right]);
      const value = (i < 0 ? 0n : sorted[i][other]) + sorted[j][other] + sorted[k][other];
      if (total === best && (lowerCost ? value >= cost : value <= cost)) continue;
      best = total;
      cost = value;
      chosen = i < 0 ? [sorted[j], sorted[k]] : [sorted[i], sorted[j], sorted[k]];
    }
  }
  return { chosen: chosen.sort(compare), above: best < target ? above : null };
}

const quickAmount = $("quick-amount");
let direction = "buy", unit = "amount", quickRate = null, quickExpiry = Infinity;
const asCoins = (n, key) => key === "amount" ? fmtQBQ(n) + " QBQ" : fmtBTC(n) + " BTC";
const subtotal = (rows, key) => rows.reduce((n, r) => n + r[key], 0n);
function previewSwap(useMaximum = false) {
  const usd = document.querySelector("[data-unit=usd]"), live = fx();
  usd.disabled = !live;
  if (unit !== "usd" || !quickAmount.value || useMaximum!==false) quickRate = live;
  const rate = unit==="usd" ? live && readFx(quickRate) : live;
  const expired = unit==="usd" && !rate;
  quickExpiry = unit==="usd" && rate ? rate.at+120 : Infinity;
  quickAmount.readOnly = unit==="usd" && !live;
  const currency = unit === "usd" ? "sats" : unit;
  set("quick-unit",unit==="amount"?"QBQ":unit==="usd"?"USD":"BTC");
  const buying = direction === "buy";
  const side = buying ? "sell" : "buy";
  const pay = buying ? "sats" : "amount", receive = buying ? "amount" : "sats";
  set("quick-label", currency === pay ? "Amount to pay" : "Amount to receive");
  set("quick-funded-label", buying ? "Funded asks available" : "Funded bids available");
  const at = Math.max(now(), snapshot?.time || 0);
  const fresh = snapshot && Math.abs(now() - snapshot.time) < STALE;
  const opposite = r => selectable(r) && r.side === side && r.state === "open" && r.expires > at;
  const funded = fresh ? snapshot.book.filter(opposite) : [];
  const requests = fresh ? snapshot.requests.filter(opposite) : [];
  const available = subtotal(requests, currency);
  set("quick-available", "Open interest · " + (fresh ? asCoins(available, currency) : "—"));
  const max = $("quick-max");
  const largest = subtotal([...requests].sort((a,b) => a[currency] < b[currency] ? 1 : a[currency] > b[currency] ? -1 : 0).slice(0,3), currency);
  const maximum = unit === "usd" ? usdMax(largest, live) : rawAmount(largest);
  max.disabled = !largest || largest > 2100000000000000n || !maximum;
  for(const b of document.querySelectorAll("[data-portion]"))b.disabled=max.disabled;
  if (useMaximum!==false && !max.disabled) {
    const n=useMaximum===true?largest:largest*BigInt(useMaximum)/100n;
    quickAmount.value=n?(unit==="usd"?usdMax(n,rate):rawAmount(n)):"";
  }
  const input = quickAmount.value.trim(), target = unit === "usd" ? usdSats(input, rate) : targetAmount(input);
  syncRange("quick",target,max.disabled?null:largest);
  const invalid = expired || (!!input && !target);
  quickAmount.setAttribute("aria-invalid", String(invalid));
  $("quick-error").hidden = !invalid;
  set("quick-error", expired ? live ? "Quote expired. Edit the amount to use the latest rate." : "USD unavailable. Choose BTC or QBQ."
    : invalid && unit === "usd" ? "Enter a dollar amount worth at least 0.00000001 BTC, up to $21,000,000." : invalid ? "Enter a positive amount up to 21,000,000 with at most 8 decimal places. Use a decimal point." : "");
  const result = target ? bundle(requests, target, currency, buying) : { chosen: [], above: null };
  const { chosen, above } = result;
  set("quick-funded", fresh
    ? asCoins(subtotal(funded, "amount"), "amount") + " · " + asCoins(subtotal(funded, "sats"), "sats")
    : "—");
  set("quick-pay", chosen.length ? asCoins(subtotal(chosen, pay), pay) : buying ? "— BTC" : "— QBQ");
  set("quick-receive", chosen.length ? asCoins(subtotal(chosen, receive), receive) : buying ? "— QBQ" : "— BTC");
  set("quick-count", chosen.length ? chosen.length + (chosen.length === 1 ? " whole request" : " whole requests") : "Up to 3 whole requests");

  const remainder = target ? target - subtotal(chosen, currency) : 0n;
  const summary = !fresh ? "A fresh market feed is needed for this preview."
    : !requests.length && online.checked ? "No online " + side + " requests. Clear Online only in the order book to include makers with unknown availability."
    : !target ? "Enter an amount to compare open " + side + " requests."
    : !requests.length ? "No open " + side + " requests. " + asCoins(target, currency) + " remaining."
    : !chosen.length ? "No whole request fits. " + asCoins(target, currency) + " remaining."
    : remainder ? "Partial amount · " + asCoins(remainder, currency) + " remaining."
    : "Exact amount · Check each request in your wallet.";
  $("quick-estimate").hidden = !rate || !chosen.length;
  set("quick-estimate", rate && chosen.length ? "≈ " + dollarEstimate(rate,subtotal(chosen,"sats")) + " total at " + dollarEstimate(rate,100000000n) + " / BTC" : "");
  set("quick-summary", summary);
  const entry = r => html`<a href="#${r.id}" title="Request ${r.id}">
    <span>${r.id.slice(0, 6)}…${r.id.slice(-6)}</span>
    <b>${asCoins(r.amount, "amount")} · ${asCoins(r.sats, "sats")}</b>
    <span>${quote(r)} BTC/QBQ ›</span>
  </a>`;
  const container = $("quick-matches");
  const active = container.contains(document.activeElement) ? document.activeElement.href : null;
  setHTML(container, html`${chosen.map(entry)}${above && html`
    <p>Nearest larger request · ${asCoins(above[currency] - target, currency)} over</p>
    ${entry(above)}
  `}`);
  if (active) [...container.querySelectorAll("a")].find(a => a.href === active)?.focus({ preventScroll: true });
}
for(const b of document.querySelectorAll("[data-portion]"))b.addEventListener("click",()=>previewSwap(Number(b.dataset.portion)));
quickAmount.addEventListener("input", () => { quickRate=fx(); previewSwap(); });
$("quick-max").addEventListener("click", () => previewSwap(true));
$("quick-percent").addEventListener("input",e=>previewSwap(e.target.valueAsNumber));
for (const button of document.querySelectorAll("#swap-panel .quick-controls .market-tabs button")) {
  button.addEventListener("click", () => {
    if (button.dataset.direction) direction = button.dataset.direction;
    if (button.dataset.unit && unit !== button.dataset.unit) {
      unit = button.dataset.unit;
      quickAmount.value = "";
    }
    for (const choice of button.parentElement.querySelectorAll("button")) {
      choice.setAttribute("aria-pressed", String(choice === button));
    }
    previewSwap();
  });
}

function countdown(end) {
  const left = Math.max(0, end - now());
  if (left < 60) return left + "s";
  if (left < 3600) return Math.floor(left / 60) + "m " + (left % 60) + "s";
  if (left < 86400) return Math.floor(left / 3600) + "h " + Math.floor(left % 3600 / 60) + "m";
  return Math.floor(left / 86400) + "d " + Math.floor(left % 86400 / 3600) + "h";
}
function timestamp(at) {
  const date = utc(at);
  return html`<time title="${date}" datetime="${new Date(at * 1000).toISOString()}">${date.slice(5, 16)}</time>`;
}
const columns = {
  requests: ["Side", "QBQ", "BTC / QBQ", "BTC", "Expires in"],
  book: ["Side", "QBQ", "BTC / QBQ", "BTC", "Expires in"],
  fills: ["UTC", "QBQ", "BTC / QBQ", "BTC"],
  activity: ["State", "Side", "QBQ", "Updated UTC"]
};
function rowLink(r, name) {
  const label = r.kind + " " + shortHash(r.id);
  const direction = r.side ? capital(r.side) + " · " + capital(r.state) + " · " : "";
  const clock = name === "fills" ? "Settled " + utc(r.at)
    : name === "activity" ? "Updated " + utc(r.updated) : "Expires " + utc(r.expires);
  const description = direction + fmtQBQ(r.amount) + " QBQ for " + fmtBTC(r.sats) + " BTC · " + clock + " · " + label;
  const side = r.side && html`<b class="market-${r.side}">${name === "book" ? (r.side === "buy" ? "Bid" : "Ask") : capital(r.side)}</b>`;
  const amount = html`<span class="market-amount">${fmtQBQ(r.amount)}</span>`;
  const pair = html`${amount}<span class="market-price">${quote(r)}</span><span class="market-total">${fmtBTC(r.sats)}</span>`;
  const values = name === "activity"
    ? html`<span>${capital(r.state)}</span>${side}${amount}${timestamp(r.updated)}`
    : name === "fills" ? html`${timestamp(r.at)}${pair}`
    : html`${side}${pair}<time title="${utc(r.expires)}" data-until="${r.expires}">${countdown(r.expires)}</time>`;
  return html`<a class="market-row" href="#${r.id}" title="${label}" aria-label="${description}">
    <span class="sr-only">${label} · </span>${values}<span aria-hidden="true">›</span>
  </a>`;
}
const empty = {
  requests: ["No open requests", "New signed requests will appear here."],
  book: ["No funded orders", "Only verified contract deposits enter the book."],
  fills: ["No reported fills", "A matched request does not count as a trade."],
  activity: ["No recent requests", "Request changes appear here when reported."]
};
function renderRequests(rows) {
  const list = $("requests"), text = $("request-search").value.trim().toLowerCase();
  const active = list.contains(document.activeElement) ? document.activeElement : null;
  const scroll = new Map([...list.querySelectorAll("[data-levels]")].map(el => [el.dataset.levels, el.scrollTop]));
  const sides = filters.requests === "all" ? ["sell","buy"] : [filters.requests];
  const candidates = rows.filter(r => r.id.includes(text) && sides.includes(r.side));
  const matches = candidates.filter(visibleMaker).sort(compare);
  set("requests-count",matches.length);
  if (online.checked && !matches.length) {
    const count=candidates.length;
    const hint=count ? count + (count===1 ? " request has" : " requests have") + " unknown or offline status."
      : text ? "No matching request IDs." : "New requests will appear here.";
    setHTML(list,html`<div class="qx-filter-empty">
      <b role="status">No online requests${text || sides.length===1 ? " match" : ""}</b>
      <span>${hint}</span>
      <button type="button" id="show-all-statuses" class="btn">Show all statuses</button>
    </div>`);
    if(active)$("show-all-statuses").focus({preventScroll:true});
    return;
  }
  const groups = sides.map(side => {
    const group = matches.filter(r => r.side === side);
    const shown = (pages.requests+1) * PAGE;
    const links = group.slice(0,shown).map(r => html`<a href="#${r.id}" class="qx-level market-${side}" title="${shortHash(r.id)} · ${fmtQBQ(r.amount)} QBQ for ${fmtBTC(r.sats)} BTC">
      <b>${fx() ? estimate(r.sats, r.amount) : quote(r)}</b><span>${fmtQBQ(r.amount)}</span><span>${fmtBTC(r.sats)}</span>
      <div class="qx-level-info">
        <small>${fx() ? quote(r)+" BTC" : "BTC / QBQ"}</small>
        <small class="maker-status" data-status="${presence(r)}" title="Maker availability">${presence(r)}</small>
        <em title="${utc(r.expires)}">${presence(r)==="Offline"?"Details":side === "buy" ? "Sell" : "Buy"} · ${countdown(r.expires).split(" ")[0]}</em>
      </div>
      <span class="sr-only">${capital(side)} request ${shortHash(r.id)}</span>
    </a>`);
    return html`<div class="qx-side">
      <div class="qx-side-title"><b class="market-${side}">${capital(side)} requests · ${group.length}</b><span>${fmtQBQ(subtotal(group,"amount"))} QBQ</span></div>
      ${links.length ? html`<div class="qx-level qx-head"><span>${fx() ? "USD / QBQ" : "BTC / QBQ"}</span><span>QBQ</span><span>BTC</span></div><div data-levels="${side}">${links}</div>`
        : html`<p>${text ? "No matching IDs" : "No " + (online.checked?"online":"open") + " " + side + " requests"}</p>`}
    </div>`;
  });
  const more = sides.some(s => matches.filter(r => r.side===s).length > (pages.requests+1)*PAGE);
  setHTML(list,html`${groups}${more && html`<div class="market-pager"><button type="button" data-page-step="1">Show more</button></div>`}`);
  for (const group of list.querySelectorAll("[data-levels]")) group.scrollTop = scroll.get(group.dataset.levels)||0;
  if (active) [...list.querySelectorAll("a,button")].find(el => el.href ? el.href===active.href : el.dataset.pageStep===active.dataset.pageStep)?.focus({preventScroll:true});
}
function renderList(name, rows) {
  if (name === "requests") return renderRequests(rows);
  const list = $(name);
  const filter = filters[name] || "all";
  const matches = filter === "all" ? rows : rows.filter(r => (name === "activity" ? r.state : r.side) === filter);
  const last = Math.ceil(matches.length / PAGE) - 1;
  const page = pages[name] = Math.max(0, Math.min(last, pages[name]));
  const current = matches.slice(page * PAGE, (page + 1) * PAGE);
  const [label, hint] = filter === "all" ? empty[name] : ["No matches", "Select all to see the other entries."];
  if (!current.length) {
    setHTML(list, html`<div class="market-empty"><b>${label}</b><span>${hint}</span></div>`);
    return;
  }
  const focused = list.contains(document.activeElement) ? document.activeElement : null;
  setHTML(list, html`
    <div class="market-row market-columns">${columns[name].map(t => html`<span>${t}</span>`)}</div>
    ${current.map(r => rowLink(r, name))}
    ${last > 0 && html`<div class="market-pager">
      <button type="button" data-page-step="-1" aria-disabled="${page === 0}">Previous</button>
      <span>${page + 1} of ${last + 1}</span>
      <button type="button" data-page-step="1" aria-disabled="${page === last}">Next</button>
    </div>`}
  `);
  if (focused) {
    const next = [...list.querySelectorAll("a,button")].find(el => el.href
      ? el.href === focused.href : el.dataset.pageStep === focused.dataset.pageStep);
    next?.focus({ preventScroll: true });
  }
}

function showDetails() {
  const id = location.hash.slice(1);
  if (!isHash(id)) {
    if (dialog.open) dialog.close();
    return;
  }
  const row = records.get(id);
  const content = $("detail-content");
  const changed = selected?.id === id && row && selected.state !== row.state;
  if (!row) {
    if (!snapshot && !dialog.open) return;
    set("detail-title", "Entry unavailable");
    set("detail-state", snapshot ? "This ID is outside the latest feed. Check your wallet for its history."
      : "Current status unavailable. Check your wallet before acting.");
    setHTML(content, html`<dl><div><dt>Public ID</dt><dd id="selected-id">${id}</dd></div></dl>`);
    selected = null;
    lastDetail = "";
  } else {
    const { kind, amount, sats, maker, taker, side } = row;
    const state = kind === "Fill" ? "Settled" : capital(row.state);
    const detail = [kind, id, state, maker, taker, amount, sats, side, row.created, row.updated, row.expires, row.at, fx()?.cents].join("/");
    if (detail !== lastDetail) {
      set("detail-title", kind === "Fill" ? "Settled fill" : kind + " to " + side + " QBQ");
      set("detail-state", (changed ? "Status changed · " : "") + state + (kind === "Request"
        ? " · Signed interest only. No funds reserved." : kind === "Order" ? " · Contract-backed offer" : ""));
      const field = (key, val) => html`<div><dt>${key}</dt><dd>${val}</dd></div>`;
      setHTML(content, html`<dl>
        ${field("Amount", fmtQBQ(amount) + " QBQ")}
        ${field("Total", fmtBTC(sats) + " BTC" + (fx() ? " · ≈ " + estimate(sats) : ""))}
        ${kind==="Fill"?"":field("Maker status",presence(row))}
        ${field("Price", quote(row, true) + " BTC / QBQ")}
        ${kind === "Fill" ? field("Settled", utc(row.at)) : [
          field("Created", utc(row.created)), field("Updated", utc(row.updated)), field("Expiry", utc(row.expires))]}
        <div><dt>${kind} ID</dt><dd id="selected-id">${id}</dd></div>
        ${field("Maker ID", maker)}
        ${taker && field("Taker ID", taker)}
      </dl>`);
      lastDetail = detail;
    }
    selected = row;
  }
  $("proof-row").hidden = row?.kind !== "Request";
  if (row?.kind === "Request") $("request-proof").href = config.api + "/v1/market/" + id;
  else $("request-proof").removeAttribute("href");
  if (!dialog.open) {
    set("copy-result", "");
    dialog.showModal();
  }
}
dialog.addEventListener("close", () => {
  if (isHash(location.hash.slice(1))) history.replaceState(null, "", location.pathname + location.search);
  lastDetail = "";
  selected = null;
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
function followLink() {
  if (location.hash === "#quick") showMode(false);
  if (location.hash === "#recovery") $("recovery").open = true;
  showDetails();
}
window.addEventListener("hashchange", followLink);
followLink();

function signal(text, mode, warning = "") {
  set("market-signal", text);
  $("market-signal").dataset.mode = mode;
  set("market-warning", warning);
  $("market-warning").hidden = !warning;
}
function unavailable(reason) {
  const stale = reason === "stale";
  signal(stale ? "Stale feed" : "Feed unavailable", "offline", stale
    ? "Snapshot over 90 seconds old. Market figures are hidden until a fresh update arrives."
    : reason === "invalid" ? "The response could not be verified as a current QBQ/BTC mainnet feed. Check your device clock."
    : "The market service did not respond. No prices or listings can be confirmed. Retrying while this page is visible.");
  set("market-time", "Retrying every 15 seconds");
  for (const id of ["price", "bid", "ask", "spread", "volume", "fills", "sell", "buy", "fx", "sell-rate", "buy-rate", "fx-time"]) set("m-" + id, "—");
  $("m-fx").title = "";
  set("m-confidence", "BTC / QBQ");
  set("m-quantity", "Settled fills");
  for (const name of ["requests", "book"]) set(name + "-count", "");
  for (const name of panels) setHTML($(name), html`<div class="market-empty"><b>Data unavailable</b></div>`);
  snapshot = null;
  $("market-chart").hidden = true;
  chart.update([],[],0);
  changeAt = Infinity;
  records.clear();
  updateDraft();
  previewSwap();
  showDetails();
}
function render() {
  if (!snapshot) return;
  const at = Math.max(now(), snapshot.time);
  if (at - snapshot.time >= STALE) return unavailable("stale");
  if (snapshot.time > now() + STALE) return unavailable("invalid");
  changeAt = snapshot.time + STALE;
  const current = r => {
    if (r.state !== "open" && r.state !== "matched") return r;
    if (r.expires <= at) return { ...r, state: "expired", updated: r.expires };
    changeAt = Math.min(changeAt, r.expires, presence(r)==="Online"?r.maker_online_until:Infinity);
    return r;
  };
  const open = row => row.state === "open";
  const activity = snapshot.activity.map(current).sort((a, b) => b.updated - a.updated);
  const requests = snapshot.requests.map(current).filter(open).sort((a, b) => b.created - a.created);
  const book = snapshot.book.map(current).filter(open).sort(compare);
  const fills = [...snapshot.fills].sort((a, b) => b.at - a.at);
  $("market-chart").hidden = false;
  chart.update(requests.filter(visibleMaker), fills, snapshot.time, snapshot.history, fx()?.cents);
  records = new Map([...requests, ...activity, ...book, ...fills].map(r => [r.id, r]));
  const { price } = snapshot;
  const spot = fx(), ranked = requests.filter(selectable).sort(compare);
  if (spot) changeAt = Math.min(changeAt, spot.at + 120);
  set("m-fx", spot ? estimate(100000000n) : "—");
  set("m-fx-time", spot ? spot.sources.length + " sources · " + utc(spot.at).slice(11) : "Awaiting fresh rates");
  $("m-fx").title = spot ? "Estimate via the market relay · " + spot.sources.join(" · ") : "Two current sources required";
  for (const side of ["buy","sell"]) {
    const r = ranked.find(order => order.side === side);
    set("m-"+side, !r ? "—" : spot ? estimate(r.sats,r.amount) : quote(r));
    set("m-"+side+"-rate", !r ? online.checked ? "No online requests" : "No eligible requests" : (spot ? quote(r) + " " : "") + "BTC / QBQ");
  }
  updateDraft();
  set("market-time", "Updated " + utc(snapshot.time).slice(11));
  set("m-price", price ? (price.satsPerQbq / 1e8).toLocaleString("en-US", { minimumFractionDigits:8, maximumFractionDigits:12 }) : "No price yet");
  set("m-confidence", price ? "BTC / QBQ · " + price.confidence + "/100 confidence" : "Insufficient evidence");
  const bid = book.find(order => order.side === "buy");
  const ask = book.find(order => order.side === "sell");
  set("m-bid", bid ? quote(bid) : "—");
  set("m-ask", ask ? quote(ask) : "—");
  set("m-spread", spread(bid, ask));
  previewSwap();
  const day = fills.filter(r => r.at > at - 86400);
  const sum = key => day.reduce((total, row) => total + row[key], 0n);
  set("m-volume", fmtBTC(sum("sats")));
  set("m-quantity", fmtQBQ(sum("amount")) + " QBQ");
  set("m-fills", fmtInt(day.length));
  set("book-count", book.length);
  for (const [name, rows] of Object.entries({ requests, book, fills, activity })) renderList(name, rows);
  showDetails();
}

for (const name of panels) {
  const panel = $(name).closest(".market-panel");
  panel.addEventListener("click", e => {
    const button = e.target.closest("button");
    if (!button || button.getAttribute("aria-disabled") === "true") return;
    if (button.id==="show-all-statuses") {
      if (online.checked) online.click();
      online.focus({preventScroll:true});
      return;
    }
    if (button.dataset.side) {
      for (const tab of panel.querySelectorAll("[data-side]")) tab.setAttribute("aria-pressed", String(tab === button));
      filters[name] = button.dataset.side;
      pages[name] = 0;
    } else {
      pages[name] += Number(button.dataset.pageStep);
    }
    render();
  });
}
$("activity-filter").addEventListener("change", e => {
  filters.activity = e.target.value;
  pages.activity = 0;
  render();
});
$("request-search").addEventListener("input", () => {
  pages.requests=0;
  render();
});

async function refresh() {
  if (fetching || document.hidden) return;
  fetching = true;
  nextPoll = now() + INTERVAL;
  $("market-refresh").disabled = true;
  try {
    const response = await get("/v1/market", { maxAge: 0 });
    if (response.state !== "ok") return unavailable("network");
    const next = parseFeed(response.data);
    if (snapshot && next.time < snapshot.time) return unavailable("invalid");
    snapshot = next;
    signal("Feed online", "online");
    render();
  } catch {
    unavailable("invalid");
  } finally {
    fetching = false;
    $("market-refresh").disabled = false;
  }
}
function tick() {
  if (document.hidden) return;
  if (now() >= changeAt) render();
  else if (now() >= conversionExpiry) updateDraft();
  if (now() >= quickExpiry) previewSwap();
  for (const clock of document.querySelectorAll("[data-until]")) clock.textContent = countdown(Number(clock.dataset.until));
  if (now() >= nextPoll) refresh();
}
$("market-refresh").addEventListener("click", refresh);
document.addEventListener("visibilitychange", tick);
window.addEventListener("pageshow", tick);
setInterval(tick, 1000);
tick();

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
