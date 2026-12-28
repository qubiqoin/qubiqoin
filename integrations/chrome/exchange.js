import { action, allowed, decimal, fresh, idOK, lookupId, marketSnapshot, mine, now, sameRow } from "./market.mjs";
import { readLockedBook, unitPrice } from "./locked-book.js";
import { createExchangeTerminal } from "./exchange-terminal.js";
import { readFx } from "./market-math.mjs";

const deadline = t => new Date(t * 1000).toISOString().slice(0, 19).replace("T"," ") + " UTC";
const short = id => id.slice(0, 8) + "…" + id.slice(-6);
const tabs = { mine:"My requests", archive:"Earlier requests", history:"Closed requests" };
const pageSize = 8;

// No wallet, signer, storage, POST transport or archive state enters this view.
function quoteBook({ $, el, read, visible }) {
  let inFlight = false, newest = 0, session = 0, expiry;
  const wide = matchMedia("(min-width:760px)");
  const dialog = $("quoteInspect");
  let terminal = null, currentBook = null, selected = null, rate = null, rateExpiry;
  function facts(q, target) {
    target.replaceChildren();
    for (const [key, value] of [
      ["Quote ID", q.id], [q.side === "buy" ? "Bitcoin public key" : "QBQ key ID", q.owner],
      [q.side === "buy" ? "Bitcoin transaction" : "QBQ transaction", q.txid], ["Output", q.vout],
      ["Confirmations", q.confirmations], ["Checked", deadline(q.checked_at)],
      ["Quote expires", deadline(q.expires)], ["Lock threshold", deadline(q.unlock)]
    ]) target.append(el("dt", key), el("dd", value));
  }
  function dismiss() {
    selected = null;
    dialog.close();
    $("quoteFacts").replaceChildren();
    $("quoteTotals").textContent = "";
  }
  $("quoteDone").onclick = dismiss;
  dialog.oncancel = dismiss;
  function inspect(q) {
    if (!visible() || !currentBook?.ready || now() >= currentBook.invalidateAt) return;
    selected = q.id;
    $("quoteTotals").textContent = (q.side === "buy" ? "Bid" : "Ask") + " · " +
      decimal(q.qbq_qubits) + " QBQ for " + decimal(q.btc_sats) + " BTC";
    facts(q, $("quoteFacts"));
    if (!dialog.open) dialog.showModal();
  }
  function unmount() {
    dismiss();
    terminal?.dispose();
    terminal = null;
    $("quotesTerminal").replaceChildren();
  }
  function updateTerminal() {
    if (!visible() || !wide.matches) return;
    if (!terminal) {
      const downloadLink = document.createElement("a");
      downloadLink.href = "#pricing";
      downloadLink.textContent = "How quotes work";
      terminal = createExchangeTerminal({onInspect:inspect, onRefresh:refresh, downloadLink});
      $("quotesTerminal").append(terminal.root);
    }
    const book = currentBook && currentBook.invalidateAt > now() ? currentBook : null;
    const rows = book?.ready ? [...book.buy, ...book.sell] : [];
    terminal.update({rows, ready:!!book?.ready, time:book?.time, busy:inFlight,
      qbqReady:book?.qbqReady, btcReady:book?.btcReady, fxCents:readFx(rate)?.cents ?? null});
    if (selected) {
      const row = rows.find(r => r.id === selected);
      if (row) inspect(row);
      else dismiss();
    }
  }
  wide.addEventListener("change", () => wide.matches ? updateTerminal() : unmount());
  function setRate(fx) {
    clearTimeout(rateExpiry);
    rate = readFx(fx);
    if (rate) rateExpiry = setTimeout(() => setRate(null), Math.max(1, (rate.at + 120)*1000 - Date.now()));
    updateTerminal();
  }
  function side(panel, label, rows) {
    const title = el("div", undefined, "row");
    title.append(el("b", label), el("small", rows ? String(rows.length) : "—"));
    const open = new Set([...panel.querySelectorAll("details[open]")].map(d => d.dataset.id));
    const focused = panel.contains(document.activeElement) ? document.activeElement.closest("details")?.dataset.id : null;
    panel.replaceChildren(title);
    if (!rows?.length) {
      panel.append(el("p", rows ? "No current quotes" : "Unavailable", "mx-note"));
      return;
    }
    const labels = el("div", undefined, "mx-cols");
    labels.append(el("span", "BTC per QBQ"), el("span", "QBQ"), el("span", "Total BTC"));
    panel.append(labels);
    const list = el("div", undefined, "mx-quotes");
    panel.append(list);
    for (const q of rows) {
      const entry = el("details"), summary = el("summary", undefined, "mx-cols");
      entry.dataset.id = q.id;
      summary.append(el("span", unitPrice(q)), el("span", decimal(q.qbq_qubits)), el("span", decimal(q.btc_sats)));
      const details = el("dl");
      facts(q, details);
      entry.append(summary, details);
      entry.open = open.has(q.id);
      list.append(entry);
      if (focused === q.id) summary.focus({ preventScroll:true });
    }
  }
  function paint(book) {
    clearTimeout(expiry);
    currentBook = book;
    const ready = !!book?.ready;
    $("quotesStatus").textContent = ready ? "Quotes · " + deadline(book.time).slice(11) : "Quotes unavailable";
    $("quotesStatus").classList.toggle("ready", ready);
    for (const [id, name, ok] of [["quotesQbq", "QBQ", book?.qbqReady], ["quotesBtc", "Bitcoin", book?.btcReady]]) {
      $(id).textContent = name + " · " + (ok ? "Ready" : book ? "Not ready" : "Unknown");
      $(id).classList.toggle("ready", !!ok);
    }
    side($("quotesBuy"), "Bids · BTC locked", ready ? book.buy : null);
    side($("quotesSell"), "Asks · QBQ locked", ready ? book.sell : null);
    $("quotesNote").textContent = ready ?
      "The relay reports time locks with at least six confirmations. Expand a quote to inspect the output. No matching or settlement." :
      "Quotes require recent checks on both chains. The archive is separate.";
    if (book) expiry = setTimeout(() => paint(null), Math.max(1, book.invalidateAt * 1000 - Date.now()));
    updateTerminal();
  }
  async function refresh() {
    if (inFlight || !visible()) return;
    const current = session;
    inFlight = true;
    updateTerminal();
    try {
      const book = readLockedBook(await read(), now(), newest);
      if (current !== session || !visible()) return;
      if (book) newest = book.time;
      paint(book);
    } catch {
      if (current === session) paint(null);
    } finally {
      if (current === session) {
        inFlight = false;
        updateTerminal();
      }
    }
  }
  function clear() {
    session++;
    inFlight = false;
    clearTimeout(rateExpiry);
    rate = null;
    paint(null);
    unmount();
  }
  return { refresh, clear, setRate };
}

export function exchange({ $, el, api, announce, local }) {
  const storage = chrome.storage.local;
  let active = false, current = "mine", page = 0, revision = 0;
  let snapshot = null, failed = false, refreshing = null, busy = false;
  let timer, expiryTimer, secretTimer, detail = null, pendingRecord = null;
  const account = () => local.marketAccount();
  const identity = () => account()?.id;
  const visible = () => active && !document.hidden;
  const quotes = quoteBook({ $, el, read: () => api("market/locked"), visible });
  const ready = () => !failed && fresh(snapshot) && Math.abs(now() - snapshot.time) < 90;
  const marketTime = () => Math.max(now(), snapshot?.time || 0);
  const hasPending = () => !!identity() && pendingRecord?.owner === identity();
  const field = text => el("p", text, "mx-note");
  function box(...children) {
    const container = el("div", undefined, "mx-box");
    container.append(...children);
    return container;
  }
  function button(text, handler, cls = "secondary", disabled = false) {
    const b = el("button", text, cls);
    b.type = "button";
    b.disabled = disabled;
    b.onclick = handler;
    return b;
  }
  function note(text = "", bad = false) {
    $("marketNotice").hidden = !text;
    $("marketNotice").textContent = text;
    $("marketNotice").classList.toggle("problem", bad);
  }
  function reset() {
    clearTimeout(secretTimer);
    local.cancelMarket();
    revision++;
    detail = null;
    const password = $("marketPassword");
    if (password) password.value = "";
    $("marketReview").replaceChildren();
    $("marketReview").hidden = true;
    $("marketBody").hidden = false;
    $("exchange").classList.remove("mx-reviewing");
  }
  function select(tab, selectedPage = 0) {
    if (busy || !Object.hasOwn(tabs,tab)) return;
    reset();
    current = tab;
    page = selectedPage;
    note();
    document.querySelector("main").scrollTop = 0;
    render();
  }
  async function refresh() {
    if (!visible()) return;
    if (refreshing) return refreshing;
    refreshing = (async () => {
      try {
        const result = marketSnapshot(await api("market"));
        if (!visible()) return;
        if (!fresh(result) || (fresh(snapshot) && result.time < snapshot.time)) throw new Error();
        snapshot = result;
        failed = false;
      } catch { failed = true; }
      finally {
        refreshing = null;
        if (visible()) {
          quotes.setRate(ready() ? snapshot.fx : null);
          render();
        }
      }
    })();
    $("marketRefresh").disabled = true;
    return refreshing;
  }
  function access() {
    const owner = account();
    if (owner?.id) return box(el("b", "Your market ID"), el("code", owner.id),
      field("Only the maker or a matched participant can cancel."));
    if (owner) return box(field("Derive your existing market ID locally."),
      button("Open market ID", () => show(null,"identity")));
    return box(field("Browse the archive or open your original wallet to cancel."),
      button(local.hasWallet() ? "Open my wallet" : "Open wallet", () => local.open()));
  }
  function list() {
    const panel = box(el("h2", tabs[current]));
    if (!ready()) { panel.append(field("Waiting for the current archive.")); return panel; }
    const rows = current === "mine" ? [...snapshot.all.values()].filter(r => mine(r,identity())) :
      current === "history" ? snapshot.activity : snapshot.legacy_requests;
    if (!rows.length) {
      panel.append(field(current === "mine" ? "No requests for this market ID." :
        current === "history" ? "No recent cancellations or expirations." : "No earlier requests remain open."));
      return panel;
    }
    const last = Math.ceil(rows.length / pageSize) - 1;
    page = Math.min(last,page);
    for (const row of rows.slice(page * pageSize, (page + 1) * pageSize)) {
      const item = button("", () => show(row), "mx-item", busy);
      const left = el("div");
      left.append(el("b", (row.side === "buy" ? "Buy" : "Sell") + " request"),
        el("small", short(row.id)));
      const right = el("div");
      right.append(el("b", row.state !== "cancelled" && row.expires <= marketTime() ? "expired" : row.state),
        el("small", new Date(row.updated * 1000).toLocaleDateString()));
      item.append(left, right);
      panel.append(item);
    }
    if (last) {
      const nav = el("div", undefined, "row");
      nav.append(button("Previous", () => select(current,page-1), "secondary", !page || busy),
        el("span", (page+1)+" / "+(last+1)), button("Next", () => select(current,page+1), "secondary", page===last || busy));
      panel.append(nav);
    }
    return panel;
  }
  function eligible(row) {
    return ready() && allowed("cancel", row, identity(), marketTime()) && sameRow(row, snapshot.all.get(row.id));
  }
  function valid(d) {
    if (!d || d !== detail || !visible() || d.owner?.address !== account()?.address ||
        d.owner?.id !== identity() || performance.now() - d.began >= 120000) return false;
    if (d.kind === "identity") return !!d.owner && !d.owner.id;
    return d.kind === "cancel" && eligible(d.row);
  }
  function show(row, kind = "") {
    if (busy) return;
    reset();
    note();
    document.querySelector("main").scrollTop = 0;
    const d = detail = {kind,row,owner:account(),began:performance.now()};
    $("marketBody").hidden = true;
    $("exchange").classList.add("mx-reviewing");
    const panel = $("marketReview");
    panel.hidden = false;
    panel.append(button("Back", () => select(current,page),"mx-back"));
    if (kind === "identity") {
      panel.append(el("h2", "Open your market ID"),field("Your ID is derived on this device."));
    } else {
      const terms = box(el("h2", kind ? "Cancel request" : "Request details"),
        field("Original " + row.side + " request"),el("strong",decimal(row.qbq_qubits)+" QBQ · "+decimal(row.btc_sats)+" BTC"),
        field("Original expiry · "+deadline(row.expires)), field("Request ID"), el("code",row.id),
        field("Maker"),el("code",row.maker));
      if (row.taker) terms.append(field("Matched participant"),el("code",row.taker));
      const state = field("");
      state.id = "marketDetailState";
      terms.append(state);
      panel.append(terms);
      if (!kind) {
        if (eligible(row)) {
          const proceed = button("Review cancellation", () => show(row,"cancel"),"primary");
          proceed.id = "marketProceed";
          panel.append(proceed);
        }
        if (!identity()) panel.append(access());
        paintReview();
        return;
      }
      panel.append(field("Signing as"),el("code",identity()),field("The cancellation remains public. It moves no funds and requires no refund."));
    }
    const form = el("form", undefined, "mx-box");
    form.autocomplete = "off";
    const yes = el("input");
    yes.type = "checkbox";
    yes.id = "marketAgree";
    yes.required = true;
    const check = el("label","I checked the request ID and want to cancel it.","mx-check");
    check.prepend(yes);
    const password = el("input");
    password.id = "marketPassword";
    password.type = "password";
    password.maxLength = 512;
    password.autocomplete = "off";
    password.required = true;
    const hint = el("label","Wallet password");
    hint.htmlFor = password.id;
    const submit = el("button",kind === "identity" ? "Open market ID" : "Sign and cancel","primary");
    submit.id = "marketApprove";
    if (kind === "cancel") form.append(check);
    form.append(hint,password,submit);
    form.onsubmit = event => {
      event.preventDefault();
      const secret = password.value;
      password.value = "";
      if (!secret || !valid(d) || (kind === "cancel" && !yes.checked)) return;
      run(() => sign(d,secret));
    };
    panel.append(form);
    secretTimer = setTimeout(() => {
      if (!busy && detail === d) { select(current,page); note("Review expired. Check the request again.",true); }
    },120000);
    paintReview();
  }
  function paintReview() {
    const row = detail?.row;
    const state = $("marketDetailState");
    if (state && row) state.textContent = "Status · " + (!ready() || !sameRow(row,snapshot.all.get(row.id)) ?
      "Refresh and reopen this record" : row.state !== "cancelled" && row.expires <= marketTime() ? "expired" : row.state);
    const next = $("marketProceed"), submit = $("marketApprove");
    if (next) next.disabled = busy || !eligible(row) || hasPending();
    if (submit) submit.disabled = busy || !valid(detail) || hasPending();
  }
  async function run(handler) {
    if (busy || !visible()) return;
    const ticket = revision;
    busy = true;
    note("Verifying locally…");
    render();
    try {
      await navigator.locks.request("qbq-market", {ifAvailable:true}, async lock => {
        if (!lock || !visible() || ticket !== revision) throw new Error();
        pendingRecord = (await storage.get("marketPending")).marketPending;
        if (!visible() || ticket !== revision) throw new Error();
        await handler();
      });
    } catch (error) {
      if (active && ticket === revision) note(hasPending() ? "No confirmation. Check the request ID before retrying." :
        local.marketError(error) || "Cannot verify this request. Refresh and review again.",true);
    } finally {
      busy = false;
      if (visible()) render();
    }
  }
  async function sign(d, secret) {
    if (hasPending() || !valid(d)) throw new Error();
    if (d.kind === "identity") {
      await local.marketWork("identity",d.owner,null,secret);
      if (visible()) { reset(); note("Market ID available on this device."); }
      return;
    }
    await refresh();
    if (!valid(d)) throw new Error();
    const {row,owner} = d;
    const proof = await api("market/" + row.id);
    if (!valid(d) || !proof?.publish || !Object.hasOwn(proof,"matching") || proof.cancel !== null) throw new Error();
    const intent = {action:action("cancel",row), maker:row.maker, taker:row.taker, issued:row.created, proof};
    const envelope = await local.marketWork("sign",owner,intent,secret);
    if (!valid(d) || !idOK(envelope.id) || envelope.signed?.action?.kind !== "cancel") throw new Error();
    const record = {owner:owner.id,id:envelope.id,message:JSON.stringify(envelope.signed)};
    await storage.set({marketPending:record});
    if (!valid(d)) throw new Error();
    pendingRecord = record;
    await post(record,envelope);
  }
  function retryable(signed) {
    const a = signed?.action;
    if (!ready() || a?.kind !== "cancel" || !idOK(a.id)) return false;
    const r = snapshot.all.get(a.id);
    if (!r || !mine(r,identity()) || a.side !== r.side || a.qbq_qubits !== r.qbq_qubits ||
        a.btc_sats !== r.btc_sats || a.expires !== r.expires) return false;
    // The relay can re-acknowledge an identical cancellation after expiry.
    return r.state === "cancelled" || (eligible(r) && Math.abs(now() - a.created) <= 90);
  }
  async function post(record,envelope) {
    const ticket = revision, message = envelope.signed;
    await refresh();
    if (!visible() || ticket !== revision || identity() !== record.owner || !hasPending() ||
        pendingRecord.id !== record.id || envelope.id !== record.id || JSON.stringify(message) !== record.message ||
        !retryable(message)) throw new Error();
    const result = await announce(message);
    if (result?.ok !== true || result.id !== record.id || result.request_id !== message.action.id) throw new Error();
    await storage.remove("marketPending");
    pendingRecord = null;
    if (!visible() || ticket !== revision || record.owner !== identity()) return;
    reset();
    current = "mine";
    page = 0;
    note("Request cancelled. No funds moved.");
    await refresh();
  }
  function paintPending() {
    const root = $("marketPending");
    root.hidden = !hasPending();
    root.replaceChildren();
    if (root.hidden) return;
    const record = pendingRecord;
    let signed;
    try { signed = JSON.parse(record.message); } catch { /* Never relay unreadable data. */ }
    const cancellation = signed?.action?.kind === "cancel";
    root.append(el("b",cancellation ? "Unconfirmed cancellation" : "Previous announcement disabled"));
    const id = signed?.action?.id || record.id;
    if (idOK(id)) root.append(el("code",id),button("Check request ID",() => lookup(id),"secondary",busy));
    if (cancellation) {
      root.append(button("Retry identical cancellation", () => run(async () => {
        if (!hasPending() || pendingRecord.id !== record.id) throw new Error();
        const envelope = await local.marketWork("verify",account(),record.message);
        await post(record,envelope);
      }),"secondary",busy || !retryable(signed)));
    }
    root.append(field("Dismissing this reminder does not change the public record."),
      button("Dismiss local reminder", () => run(async () => {
        if (!hasPending() || pendingRecord.id !== record.id) throw new Error();
        await storage.remove("marketPending");
        pendingRecord = null;
        reset();
        note("Reminder cleared.");
      }),"mx-back",busy));
  }
  function lookup(id) {
    if (!id || !ready()) return note("Enter a request ID and refresh the archive.",true);
    const row = snapshot.all.get(id);
    if (!row) return note("This ID is not in the retained archive.",true);
    show(row);
  }
  function render() {
    if (!visible()) return;
    const live = ready(), status = $("marketStatus");
    status.classList.toggle("live",live);
    status.textContent = live ? "Live · " + new Date(snapshot.time * 1000).toLocaleTimeString() :
      snapshot ? "Stale · refresh needed" : failed ? "Unavailable" : "Checking…";
    $("marketRefresh").disabled = !!refreshing || busy;
    clearTimeout(expiryTimer);
    if (live) {
      const at = marketTime();
      let next = snapshot.time + 90;
      for (const row of snapshot.legacy_requests) if (row.expires > at) next = Math.min(next,row.expires);
      expiryTimer = setTimeout(render,Math.max(1,next*1000-Date.now()+10));
    }
    paintPending();
    if (detail) { paintReview(); return; }
    for (const btn of $("exchange").querySelectorAll("[data-market]")) {
      btn.setAttribute("aria-pressed",String(current === btn.dataset.market));
      btn.disabled = busy;
    }
    $("marketIdentity").replaceChildren(access());
    $("marketList").replaceChildren(list());
  }
  function pending(value) { pendingRecord = value; render(); }
  function changed() {
    if (!active) return;
    reset();
    note();
    render();
  }
  function refreshAll() {
    refresh();
    quotes.refresh();
  }
  function navigate(showMarket) {
    clearInterval(timer);
    clearTimeout(expiryTimer);
    quotes.clear();
    reset();
    active = showMarket;
    if (!active) return;
    note();
    render();
    storage.get("marketPending").then(s => pending(s.marketPending));
    refreshAll();
    timer = setInterval(refreshAll,15000);
  }
  for (const btn of $("exchange").querySelectorAll("[data-market]")) btn.onclick = () => select(btn.dataset.market);
  $("marketRefresh").onclick = refreshAll;
  $("marketLookup").onsubmit = event => { event.preventDefault(); lookup(lookupId($("marketId").value)); };
  document.addEventListener("visibilitychange", () => {
    if (!active) return;
    if (document.hidden) { quotes.clear(); reset(); }
    else { render(); refreshAll(); }
  });
  window.addEventListener("pagehide", () => { quotes.clear(); reset(); });
  window.addEventListener("pageshow", e => { if (e.persisted && visible()) refreshAll(); });
  return {navigate,changed,pending};
}
