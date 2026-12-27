import {
  action, allowed, book, decimal, fresh, idOK, link, lookupId, marketSnapshot,
  mine, now, open, parseUnits, sameRow, suggest, REQUEST_HOURS, requestLifetime,
} from "./market.mjs";
import { readFx, usd, unitUsd } from "./market-math.mjs";
import { availability, bitcoinRate, percentOf, usdToBitcoin, bitcoinToUsd } from "./order-tools.js";

const stamp = seconds => new Date(seconds * 1000).toLocaleString();
const deadline = seconds => new Date(seconds * 1000).toISOString().slice(0, 19).replace("T"," ") + " UTC";
const durationLabel = hours => hours > 24 ? (hours / 24) + " days" : hours + (hours === 1 ? " hour" : " hours");
const short = id => id.slice(0, 9) + "…" + id.slice(-7);
const label = side => side === "buy" ? "Buy QBQ" : "Sell QBQ";
const opposite = side => side === "buy" ? "sell" : "buy";
const size = 8;
const titles = { publish:"Publish request", match:"Match request", cancel:"Cancel request" };
const bitcoinPrice = row => bitcoinRate(row.btc_sats, row.qbq_qubits) + " BTC/QBQ";

// The feed's verified price is a floating-point reference, separate from
// every signed order. Never use it as an input to a draft.
function verifiedPrice(price, fx) {
  if (!price) return ["—", ""];
  const btc = price.satsPerQbq / 1e8;
  const bitcoin = (btc < 1e-12 ? "<0.000000000001" : btc.toLocaleString("en-US",
    {minimumFractionDigits:8,maximumFractionDigits:12})) + " BTC/QBQ";
  if (!fx) return [bitcoin, ""];
  const dollars = btc * fx.cents / 100;
  return [(dollars < 1e-8 ? "<$0.00000001" : "≈ " + dollars.toLocaleString("en-US",
    {style:"currency", currency:"USD", maximumFractionDigits:8})) + "/QBQ", bitcoin];
}

export function exchange({ $, el, api, announce, local, go }) {
  const storage = chrome.storage.local;
  const duration = $("marketDuration");
  for (const h of REQUEST_HOURS) {
    const option = el("option", durationLabel(h));
    option.value = String(h);
    option.defaultSelected = h === 24;
    duration.append(option);
  }
  let active = false, current = "book", side = "buy", offer = "sell";
  let snapshot = null, failed = false, refreshing = null, timer, epoch = 0, busy = false;
  let detail = null, pendingRecord = null, secretTimer;
  let unit = "QBQ", expiryTimer;
  let inUsd = false, entryFx = null;
  const entered = { QBQ:"", BTC:"" };
  const pages = {};
  const account = () => local.marketAccount();
  const identity = () => account()?.id;
  const visible = () => active && !document.hidden;
  const ready = () => !failed && fresh(snapshot) && Math.abs(now() - snapshot.time) < 90;
  const marketTime = () => Math.max(now(), snapshot?.time || 0);
  const makerState = row => ready() ? availability(row, snapshot.time) : "Unknown";
  const onlineOnly = $("marketOnlineOnly");
  const inBook = row => !onlineOnly.checked || makerState(row) === "Online";
  const matchable = row => open(row, marketTime()) &&
    (onlineOnly.checked ? makerState(row) === "Online" : makerState(row) !== "Offline");
  function makerBadge(row) {
    const state = makerState(row);
    const badge = el("small", "Maker " + state.toLowerCase(), "mx-maker");
    badge.dataset.state = state;
    return badge;
  }
  function expiryLine(row) {
    const soon = row.expires - marketTime() <= 3600;
    const date = new Date(row.expires * 1000);
    const line = el("small", "Expires " + date.toLocaleString(undefined, {
      day:"numeric", month:"short", hour:"2-digit", minute:"2-digit",
    }), soon ? "mx-deadline soon" : "mx-deadline");
    line.title = deadline(row.expires);
    return line;
  }
  // Conversion is confined to explicit edits of an unsigned USD draft.
  function quote() {
    const fx = ready() ? readFx(snapshot.fx) : null;
    return fx && fx.cents < 100000000000 ? fx : null;
  }
  function reference(row) {
    const fx = quote();
    return fx ? "≈ " + unitUsd(row, fx) + "/QBQ · ≈ " + usd(row.btc_sats, fx) + " total" : "";
  }
  const pricing = row => [reference(row), bitcoinPrice(row)].filter(Boolean).join(" · ");
  const field = (text, cls = "mx-note") => el("p", text, cls);
  const box = (...children) => {
    const element = el("div", undefined, "mx-box");
    element.append(...children);
    return element;
  };
  const button = (text, handler, cls = "secondary", disabled = false) => {
    const node = el("button", text, cls);
    node.type = "button";
    node.disabled = disabled;
    node.onclick = handler;
    return node;
  };
  const start = () => { document.querySelector("main").scrollTop = 0; };
  function note(text = "", bad = false) {
    $("marketNotice").hidden = !text;
    $("marketNotice").textContent = text;
    $("marketNotice").classList.toggle("problem", bad);
  }

  // Mirror the Chrome payment planner's input cap. Exclude pending, immature,
  // spent and non-payment outputs. This is a draft limit before any send fee.
  async function availableQbq(address) {
    const [info, summary, page] = await Promise.all([api("info"), api("address/" + address),
      api("address/" + address + "/utxos?limit=100")]);
    const confirmed = summary?.balance?.confirmed;
    if (info?.network !== "mainnet" || info.chain_id !== "qubiqoin-mainnet-1" || info.synced !== true ||
        !Number.isSafeInteger(info.height) || info.height <= 0 || summary?.address !== address ||
        !percentOf(confirmed, 100) || summary.balance.unconfirmed !== 0 ||
        !Array.isArray(page?.utxos) || page.utxos.length > 100) return null;
    const amounts = [], seen = new Set();
    for (const coin of page.utxos) {
      if (coin?.address !== address || !idOK(coin.txid) || !Number.isSafeInteger(coin.index) ||
          coin.index < 0 || coin.index > 0xffffffff) return null;
      const id = coin.txid + ":" + coin.index;
      if (seen.has(id)) return null;
      seen.add(id);
      if (coin.kind !== "pay" || coin.spent || coin.spent_by != null || !percentOf(coin.value,100) ||
          !Number.isSafeInteger(coin.height) || coin.height <= 0 || coin.height > info.height ||
          !Number.isSafeInteger(coin.confirmations) || coin.confirmations < 1 ||
          !Number.isSafeInteger(coin.spendable_height) || coin.spendable_height > info.height ||
          typeof coin.reward !== "boolean" || (coin.reward && coin.height + 100 > info.height)) continue;
      amounts.push(coin.value);
    }
    const total = amounts.sort((a,b) => b-a).slice(0,8).reduce((sum,n) => sum+n,0);
    return total > 0 && total <= confirmed ? total : null;
  }

  const desktopOnly = "Use QBQ desktop to buy QBQ. Chrome can compare BTC and USD amounts but cannot verify a Bitcoin balance.";
  const addressNotice = "Signing and retrying check your public address and spendable QBQ with the public node. Active sales and matches count toward your limit. No coins are locked.";
  const paysBtc = (kind, row) => (kind === "publish" && row.side === "buy") ||
    (kind === "match" && row.side === "sell");
  class BudgetError extends Error {}

  function remainingQbq(balance, owner, retryId) {
    if (!ready() || !owner || owner !== identity() || !Number.isSafeInteger(balance) || balance < 0) return null;
    const at = marketTime();
    let remaining = balance;
    // One record per ID even if the feed repeats it in activity. The
    // counterparty of a buy request owes QBQ once that request is matched.
    for (const row of snapshot.all.values()) {
      if (row.id === retryId || row.expires <= at || !["open", "matched"].includes(row.state)) continue;
      if ((row.maker === owner && row.side === "sell") || (row.taker === owner && row.side === "buy")) {
        remaining -= row.qbq_qubits;
        if (remaining <= 0) return 0;
      }
    }
    return remaining;
  }
  async function checkBudget(kind, row, owner, retryId) {
    if (kind === "cancel") return;
    if (paysBtc(kind, row)) throw new BudgetError(desktopOnly);
    if (!visible() || !ready() || !owner?.id || owner.id !== identity()) throw new Error();
    const unavailable = "Cannot verify available QBQ. Check your balance and pending activity, then try again.";
    if (local.pendingId()) throw new BudgetError(unavailable);
    const balance = await availableQbq(owner.address).catch(() => null);
    const left = remainingQbq(balance, owner.id, retryId);
    if (!visible() || owner.address !== account()?.address || local.pendingId() || left === null)
      throw new BudgetError(unavailable);
    if (row.qbq_qubits > left) throw new BudgetError("Only " + decimal(left) +
      " QBQ available after active requests and matches. Reduce the amount or cancel another request.");
  }

  // Perform an address lookup only after a deliberate action. Coalesce a drag
  // into one lookup and discard stale results after an edit or wallet switch.
  function shareButtons(prefix, inputId) {
    const group = $(prefix + "Sizing"), input = $(inputId), maximum = $(prefix + "Max");
    const caption = el("small"), output = el("output"), slider = el("input");
    const description = "Use available QBQ before fees. Checks your address with the public node.";
    group.title = maximum.title = description;
    group.setAttribute("role","group");
    group.setAttribute("aria-label","Share of available QBQ before fees");
    slider.type = "range";
    slider.min = 0;
    slider.max = 100;
    slider.step = 1;
    slider.id = prefix + "Percent";
    slider.setAttribute("aria-label", "Percentage of available QBQ");
    output.setAttribute("for",slider.id);
    let sequence = 0, debounce;
    const eligible = () => visible() && !detail && !busy && account() &&
      (prefix === "quick" ? current === "book" && side === "sell" && unit === "QBQ"
        : current === "publish" && offer === "sell");
    function display(percent) {
      slider.value = percent;
      slider.setAttribute("aria-valuetext", percent + "%");
      slider.style.setProperty("--percent", percent + "%");
      output.textContent = percent + "%";
    }
    function reset() {
      clearTimeout(debounce);
      sequence++;
      group.removeAttribute("aria-busy");
      if (prefix === "quick") $("quickResults").inert = false;
      caption.textContent = "Sizing checks your address with the public node.";
      display(0);
    }
    function fill(percent, drag = false) {
      reset();
      if (!eligible()) return;
      if (!percent) {
        input.value = "";
        input.dispatchEvent(new Event("input",{bubbles:true}));
        return;
      }
      if (local.pendingId()) return note("Check your pending payment before using the balance.", true);
      const address = account().address, request = sequence, ticket = epoch;
      const valid = () => request === sequence && epoch === ticket && eligible() && account().address === address;
      display(percent);
      group.setAttribute("aria-busy","true");
      if (prefix === "quick") $("quickResults").inert = true;
      else updateRate();
      caption.textContent = "Checking available QBQ…";
      debounce = setTimeout(async () => {
        if (!valid()) return;
        const balance = await availableQbq(address).catch(() => null);
        if (!valid()) return;
        const left = remainingQbq(balance, identity());
        const amount = percentOf(left, percent);
        group.removeAttribute("aria-busy");
        if (local.pendingId() || !amount) {
          reset();
          if (prefix === "publish") updateRate();
          note(left === 0 ? "Active requests and matches already use your available QBQ." :
            "No available QBQ for this shortcut. Check your balance and pending activity.", true);
          return;
        }
        input.value = decimal(amount);
        if (prefix === "quick") {
          $("quickResults").inert = false;
          entered.QBQ = input.value;
          paintQuick();
        } else updateRate();
        caption.textContent = decimal(left) + " QBQ for new requests · before fees";
        note();
      }, drag ? 140 : 0);
    }
    for (const n of [30,50]) group.append(button(n + "%", () => fill(n), "mx-share"));
    group.prepend(caption);
    group.append(slider,output);
    maximum.onclick = () => fill(100);
    slider.oninput = () => fill(slider.valueAsNumber,true);
    input.addEventListener("input", reset);
    reset();
    return (clear = false) => {
      maximum.hidden = group.hidden = !eligible();
      if (clear || group.hidden) reset();
    };
  }
  const quickSizing = shareButtons("quick", "quickAmount");
  const publishSizing = shareButtons("publish", "marketQbq");

  function resetReview() {
    clearTimeout(secretTimer);
    local.cancelMarket();
    epoch++;
    quickSizing(true);
    publishSizing(true);
    detail = null;
    const password = $("marketPassword");
    if (password) password.value = "";
    $("marketReview").replaceChildren();
    $("marketReview").hidden = true;
    $("marketBody").hidden = false;
    $("exchange").classList.remove("mx-reviewing");
  }
  function select(tab) {
    if (busy) return;
    resetReview();
    current = tab;
    note();
    start();
    render();
  }

  function status() {
    const status = $("marketStatus");
    status.classList.toggle("live", ready());
    status.textContent = ready() ? "Live · " + new Date(snapshot.time * 1000).toLocaleTimeString()
      : snapshot ? "Stale · refresh needed" : failed ? "Unavailable" : "Checking…";
    $("marketRefresh").disabled = !!refreshing || busy;
    const price = ready() && snapshot.price;
    const fx = quote(), strip = $("marketFx");
    clearTimeout(expiryTimer);
    strip.hidden = !fx;
    strip.replaceChildren();
    if (fx) {
      strip.append(el("b","BTC ≈ " + usd(100_000_000, fx)),
        el("small", "USD estimate · " + fx.sources.length + " sources · " +
          new Date(fx.at * 1000).toLocaleTimeString([], {hour:"2-digit", minute:"2-digit"})));
      strip.title = fx.sources.join(", ");
    } else strip.removeAttribute("title");
    // A public quote, open request or the feed itself may expire between
    // polls. Remove the relevant estimate or action at the first deadline.
    if (ready()) {
      const at = marketTime();
      let next = Math.min(fx ? fx.at + 120 : Infinity, snapshot.time + 90);
      for (const row of [...snapshot.all.values(), ...snapshot.orders]) {
        if (row.expires > at && ["open", "matched"].includes(row.state)) next = Math.min(next, row.expires);
        if (makerState(row) === "Online") next = Math.min(next, row.maker_online_until);
      }
      expiryTimer = setTimeout(() => { if (visible()) render(); }, Math.max(1, next * 1000 - Date.now() + 10));
    }
    const [primary, bitcoin] = verifiedPrice(price, fx);
    $("marketPrice").textContent = primary;
    $("marketPriceBtc").textContent = bitcoin;
    $("marketPriceBtc").hidden = !bitcoin;
    $("marketConfidence").textContent = price ? "Confidence " + price.confidence + "%" : "No verified price";
  }
  async function refresh() {
    if (!visible()) return;
    if (refreshing) return refreshing;
    const job = (async () => {
      try {
        const result = marketSnapshot(await api("market"));
        if (!visible()) return;
        // Never cache a future-dated snapshot. Otherwise an invalid high
        // timestamp could block recovery on every subsequent refresh.
        if (!fresh(result) || (snapshot && fresh(snapshot) && result.time < snapshot.time)) throw new Error();
        snapshot = result;
        failed = false;
      } catch { failed = true; }
      finally {
        refreshing = null;
        if (visible()) render();
      }
    })();
    refreshing = job;
    status();
    return job;
  }
  function share(row) {
    const copy = button("Copy public link", async () => {
      try {
        await navigator.clipboard.writeText(link(row.id));
        copy.textContent = "Link copied";
      } catch { note("Select and copy the public link below.", true); }
    });
    const url = el("a", link(row.id));
    url.href = link(row.id);
    url.target = "_blank";
    url.rel = "noreferrer";
    return box(copy, url);
  }
  function terms(row, showId = true) {
    const group = box(
      el("h2", "Maker wants to " + row.side + " QBQ"),
      el("strong", decimal(row.qbq_qubits) + " QBQ · " + decimal(row.btc_sats) + " BTC"),
    );
    const indicative = field(reference(row), "mx-dollars");
    indicative.id = "marketDetailFx";
    indicative.hidden = !indicative.textContent;
    group.append(indicative, field(bitcoinPrice(row)), field("Expires " + deadline(row.expires), "mx-expiry-line"));
    if (showId && row.state === "open") {
      const status = makerBadge(row);
      status.id = "marketMakerState";
      group.append(status);
    }
    group.append(field("Maker’s public market ID"), el("code", row.maker));
    if (row.taker) group.append(field("Matched participant"), el("code", row.taker));
    if (showId) group.append(field("Request ID"), el("code", row.id));
    return group;
  }
  function show(row, kind = "") {
    if (busy) return;
    resetReview();
    note();
    start();
    detail = { kind, row, owner:account(), began:performance.now() };
    $("marketBody").hidden = true;
    $("exchange").classList.add("mx-reviewing");
    const panel = $("marketReview");
    panel.hidden = false;
    const back = button("Back", () => select(current), "mx-back");
    panel.append(back);
    if (kind === "identity") {
      panel.append(el("h2", "Open your market ID"),
        field("Your wallet derives a separate public ID locally. This step never sends a message to the market."));
    } else {
      if (kind) panel.append(el("h2", titles[kind]));
      if (kind === "publish") panel.append(field(durationLabel(row.hours) + " · Fixed terms. The expiry below stays fixed during review."));
      panel.append(terms(row, kind !== "publish"));
      if (!kind) {
        const state = field("");
        state.id = "marketDetailState";
        panel.append(state);
        for (const op of ["match", "cancel"]) if (allowed(op, row, identity())) {
          const next = button(op === "match" ? "Review exact match" : "Review cancellation",
            () => show(row, op), "primary", !ready());
          next.id = "marketProceed";
          panel.append(next);
        }
        if (!identity()) panel.append(access());
        panel.append(share(row));
        paintReview();
        return;
      }
      if (paysBtc(kind, row)) {
        panel.append(field(desktopOnly, "mx-boundary"));
        if (kind === "match") panel.append(share(row));
        paintReview();
        return;
      }
      if (kind !== "cancel") panel.append(field(addressNotice));
      panel.append(field(kind === "match"
        ? "You want to " + label(opposite(row.side)).replace("QBQ", "the full quantity").toLowerCase() + ". Matching only records mutual interest."
        : kind === "cancel" ? "Cancel the public request. The signed history remains visible."
        : "The exact amounts and your market ID will be public. Anyone can view and share this request."));
      panel.append(field("Signing as"), el("code", identity()),
        field("This signature cannot spend or lock funds. Never send a direct payment based on a match.", "mx-boundary"));
    }
    const form = el("form", undefined, "mx-box");
    form.autocomplete = "off";
    const password = el("input");
    password.id = "marketPassword";
    password.type = "password";
    password.maxLength = 512;
    password.autocomplete = "off";
    password.required = true;
    const check = el("label", "I checked the public terms and understand this is a request only.");
    const yes = el("input");
    yes.type = "checkbox";
    yes.id = "marketAgree";
    yes.required = true;
    check.prepend(yes);
    check.className = "mx-check";
    const hint = el("label", "Wallet password");
    hint.htmlFor = password.id;
    const submit = el("button", kind === "identity" ? "Open market ID" : "Sign and " +
      ({ publish:"publish", match:"match", cancel:"cancel" })[kind], "primary");
    submit.id = "marketApprove";
    if (kind !== "identity") form.append(check);
    form.append(hint, password, submit);
    form.onsubmit = event => {
      event.preventDefault();
      const secret = password.value;
      password.value = "";
      if (!secret || (kind !== "identity" && !yes.checked)) return;
      run(() => sign(detail, secret));
    };
    panel.append(form);
    secretTimer = setTimeout(() => {
      if (!busy && detail) { select(current); note("Review expired. Check the terms again.", true); }
    }, 120000);
    paintReview();
  }
  function validDetail(d) {
    if (!d || d.owner?.address !== account()?.address || d.owner?.id !== identity()) return false;
    if (d.kind === "identity") return !!d.owner && !d.owner.id;
    return !paysBtc(d.kind, d.row) && ready() && d.row.expires > marketTime() && performance.now() - d.began < 120000 &&
      allowed(d.kind, d.row, identity()) &&
      (d.kind !== "publish" || !inUsd || !!quote()) &&
      (d.kind !== "match" || matchable(snapshot.all.get(d.row.id))) &&
      (d.kind === "publish" || sameRow(d.row, snapshot.all.get(d.row.id)));
  }
  function paintReview() {
    if (!detail) return;
    const state = $("marketDetailState");
    if (state) {
      const r = detail.row;
      const expired = ["open", "matched"].includes(r.state) && r.expires <= marketTime();
      state.textContent = "Status · " + (expired ? "expired" :
        !ready() || !sameRow(r, snapshot.all.get(r.id)) ? "refresh needed" : r.state);
    }
    const indicative = $("marketDetailFx");
    if (indicative && detail.row) {
      indicative.textContent = reference(detail.row);
      indicative.hidden = !indicative.textContent;
    }
    const submit = $("marketApprove");
    const live = snapshot?.all.get(detail.row?.id);
    const signal = $("marketMakerState");
    const online = live && open(live, marketTime()) ? makerState(live) : "Unknown";
    if (signal) {
      signal.textContent = "Maker " + online.toLowerCase();
      signal.dataset.state = online;
    }
    if (submit) submit.disabled = busy || !validDetail(detail) || hasPending();
    const proceed = $("marketProceed");
    if (proceed) proceed.disabled = busy || !ready() || detail.row.expires <= marketTime() || !sameRow(detail.row, snapshot.all.get(detail.row.id)) ||
      (!mine(detail.row, identity()) && !matchable(live)) ||
      !allowed(mine(detail.row, identity()) ? "cancel" : "match", detail.row, identity());
    if (!busy && ((submit && !validDetail(detail)) || proceed?.disabled)) {
      note(online === "Offline" ? "Maker offline. Wait for a new check-in before matching." :
        ready() && onlineOnly.checked && open(live, marketTime()) && !mine(live, identity()) && online === "Unknown"
          ? "Maker status unknown. Clear Online only in the order book to include unknown makers." :
        "Stale or changed request. Refresh the market and check the current terms.", true);
    } else if (!busy && /^Maker (offline|status unknown)\./.test($("marketNotice").textContent)) note();
  }
  function access() {
    const owner = account();
    if (owner?.id) return box(el("b", "Your market ID"), el("code", owner.id),
      field("This public ID identifies your signed requests across sessions."));
    if (owner) return box(field("Use your password once to derive your market ID locally."),
      button("Open market ID", () => show(null, "identity")));
    return box(field("You can browse without a wallet. Only your own local wallet can sign a request."),
      button(local.hasWallet() ? "Open my wallet" : "Create wallet", () => local.open()));
  }

  // One lock covers the submitted message across all popups/tabs. Persist
  // only the public signature envelope so uncertain replies can be checked
  // and explicitly retried without creating another request or nonce.
  const hasPending = () => !!identity() && pendingRecord?.owner === identity();
  async function run(handler) {
    if (busy || !visible()) return;
    const ticket = epoch;
    busy = true;
    start();
    note("Verifying locally…");
    render();
    try {
      await navigator.locks.request("qbq-market", { ifAvailable:true }, async lock => {
        if (!lock || !visible() || ticket !== epoch) throw new Error();
        pendingRecord = (await storage.get("marketPending")).marketPending;
        if (!visible() || ticket !== epoch) throw new Error();
        await handler();
      });
    } catch (error) {
      if (active && ticket === epoch) note(error instanceof BudgetError ? error.message : hasPending() ? "No confirmation. Check the request ID before retrying." :
        local.marketError(error) || "Could not verify the market or wallet. Refresh and review again.", true);
    } finally {
      busy = false;
      if (visible()) render();
    }
  }
  async function sign(d, secret) {
    if (hasPending() || !visible() || !validDetail(d)) throw new Error();
    if (d.kind === "identity") {
      await local.marketWork("identity", d.owner, null, secret);
      if (visible()) { resetReview(); note("Market ID available on this device."); }
      return;
    }
    await refresh();
    if (detail !== d || !visible() || !validDetail(d)) throw new Error();
    const { kind, row, owner } = d;
    const proof = kind === "publish" ? null : await api("market/" + row.id);
    if (detail !== d || !visible() || !validDetail(d)) throw new Error();
    await checkBudget(kind, row, owner);
    if (!visible() || detail !== d || !validDetail(d) || (proof &&
      (!Object.hasOwn(proof, "matching") || !Object.hasOwn(proof, "cancel")))) throw new Error();
    const intent = { action:action(kind, row), maker:row.maker, taker:row.taker,
      issued:kind === "publish" ? 0 : row.created, proof };
    const envelope = await local.marketWork("sign", owner, intent, secret);
    if (!visible() || detail !== d || !validDetail(d) || !idOK(envelope.id) ||
        Math.abs(now() - envelope.signed.action.created) > 90) throw new Error();
    const record = { owner:owner.id, id:envelope.id, message:JSON.stringify(envelope.signed) };
    await storage.set({ marketPending:record });
    pendingRecord = record;
    if (detail !== d || !validDetail(d)) throw new Error();
    await post(record, envelope);
  }
  async function post(record, envelope) {
    const message = envelope.signed;
    const id = message.action.id || envelope.id;
    const ticket = epoch;
    if (!visible() || identity() !== record.owner || record.id !== envelope.id ||
        JSON.stringify(message) !== record.message) throw new Error();
    let confirmedMatch = false;
    if (message.action.kind !== "cancel") {
      // Signing can take seconds. Re-read the journal and spendable outputs
      // before announcement, even on an identical retry after a lost reply.
      await refresh();
      if (!visible() || ticket !== epoch || !ready()) throw new Error();
      const row = snapshot.all.get(id);
      if (message.action.kind === "match" && row?.state === "matched" && row.taker === record.owner) {
        // A lost receipt may leave the maker unavailable for a new match.
        // Only the identical, locally verified signature can be retried.
        const proof = await api("market/" + id);
        if (!visible() || ticket !== epoch || !proof?.matching) throw new Error();
        const verified = await local.marketWork("verify", account(), JSON.stringify(proof.matching));
        if (verified.id !== record.id || !visible() || ticket !== epoch) throw new Error();
        confirmedMatch = true;
      }
      await checkBudget(message.action.kind, message.action, account(), id);
      if (ticket !== epoch || !hasPending() || pendingRecord.id !== record.id) throw new Error();
    }
    if (!visible() || identity() !== record.owner || record.id !== envelope.id ||
        JSON.stringify(message) !== record.message || !ready() || message.action.expires <= marketTime() ||
        (message.action.kind === "match" && !confirmedMatch && !matchable(snapshot.all.get(id))) ||
        Math.abs(now() - message.action.created) > 90) throw new Error();
    const result = await announce(message);
    if (result?.ok !== true || result.id !== envelope.id || (result.request_id && result.request_id !== id))
      throw new Error();
    await storage.remove("marketPending");
    pendingRecord = null;
    if (!visible() || record.owner !== identity()) return;
    resetReview();
    current = "mine";
    $("marketPublish").reset();
    updateRate();
    $("marketId").value = id;
    start();
    note(({ publish:"Request published", match:"Interest matched", cancel:"Request cancelled" })[message.action.kind] +
      " · " + short(id) + ". No funds moved.");
    await refresh();
  }
  function paintPending() {
    const root = $("marketPending");
    root.hidden = !hasPending();
    root.replaceChildren();
    if (root.hidden) return;
    const record = pendingRecord;
    let parsed;
    try { parsed = JSON.parse(record.message)?.action; } catch { /* Never relay unreadable data. */ }
    const id = parsed?.id || record.id;
    root.append(el("b", "Unconfirmed market announcement"));
    if (idOK(id) && Object.hasOwn(titles, parsed?.kind) && Number.isSafeInteger(parsed.qbq_qubits) &&
        Number.isSafeInteger(parsed.expires) && parsed.expires > 0 && parsed.expires <= 4102444800 &&
        Number.isSafeInteger(parsed.btc_sats) && ["buy","sell"].includes(parsed.side)) {
      root.append(field(titles[parsed.kind] + " · Maker " + parsed.side + " · " + decimal(parsed.qbq_qubits) +
        " QBQ for " + decimal(parsed.btc_sats) + " BTC"), el("code", id));
      root.append(button("Check request ID", () => lookup(id), "secondary", busy));
      const needsDesktop = paysBtc(parsed.kind, parsed);
      if (parsed.kind !== "cancel") root.append(field(needsDesktop ? desktopOnly : addressNotice));
      root.append(field("Expires " + deadline(parsed.expires)));
      const retryable = Number.isSafeInteger(parsed.created) && Math.abs(now() - parsed.created) <= 90 &&
        parsed.expires > marketTime();
      if (!retryable) root.append(field("Retry window closed. Check the request ID before dismissing this reminder."));
      root.append(button("Retry identical message", () => run(async () => {
        if (!hasPending() || pendingRecord.id !== record.id) throw new Error();
        await refresh();
        if (!visible() || !ready() || !hasPending() || pendingRecord.id !== record.id) throw new Error();
        const envelope = await local.marketWork("verify", account(), record.message);
        await post(record, envelope);
      }), "secondary", busy || !ready() || !retryable || needsDesktop));
    }
    root.append(button("Dismiss local reminder", () => run(async () => {
      if (pendingRecord?.id !== record.id) throw new Error();
      await storage.remove("marketPending");
      pendingRecord = null;
      resetReview();
      note("Reminder cleared. A published request remains public.");
    }), "mx-back", busy));
  }

  function list(key, title, rows, empty, type = "request") {
    const node = box(el("b", title + " · " + rows.length));
    if (!rows.length) {
      node.append(field(ready() ? empty : "No current data. Refresh the market."));
      return node;
    }
    // Compare quantities within this side of the book, independently of pagination.
    const largest = key === "book" ? rows.reduce((max, r) => Math.max(max, r.qbq_qubits), 0) : 0;
    const page = pages[key] = Math.min(pages[key] || 0, Math.floor((rows.length - 1) / size));
    for (const row of rows.slice(page * size, (page + 1) * size)) {
      const item = type === "request" ? button("", () => show(row), "mx-item", busy) : el("div", undefined, "mx-item");
      const left = el("div"), right = el("div");
      left.append(el("b", decimal(row.qbq_qubits) + " QBQ"));
      const fx = quote();
      if (fx) right.append(el("b","≈ " + unitUsd(row, fx) + "/QBQ", "mx-dollars"));
      right.append(el(fx ? "small" : "b", bitcoinPrice(row)));
      if (fx) right.append(el("small","≈ " + usd(row.btc_sats, fx) + " total"));
      right.append(el("small", decimal(row.btc_sats) + " BTC"));
      if (type === "trade") left.append(el("small", stamp(row.at)));
      else {
        const state = ["open","matched"].includes(row.state) && row.expires <= marketTime() ? "expired" : row.state;
        left.append(el("small", (mine(row, identity()) ? "Yours · " : "") +
          (row.side === "buy" ? "Buy" : "Sell") + " · " + state));
        if (type === "request" && state === "open") left.append(makerBadge(row));
      }
      if (largest > 0) {
        const quantity = el("meter", undefined, "mx-volume");
        quantity.max = largest;
        quantity.value = row.qbq_qubits;
        quantity.setAttribute("aria-hidden", "true");
        item.dataset.direction = row.side;
        item.append(quantity);
      }
      item.append(left, right);
      if (type === "request" && ["open","matched"].includes(row.state) && row.expires > marketTime())
        (key === "book" ? left : item).append(expiryLine(row));
      node.append(item);
    }
    if (rows.length > size) {
      const group = el("div", undefined, "row");
      group.append(button("Previous", () => { pages[key]--; render(); }, "mx-back", !page),
        field((page + 1) + " / " + Math.ceil(rows.length / size)),
        button("Next", () => { pages[key]++; render(); }, "mx-back", (page + 1) * size >= rows.length));
      node.append(group);
    }
    return node;
  }
  function lookup(id) {
    if (!id) return note("Enter a 64-character request ID or public request link.", true);
    if (!ready()) return note("Refresh the market before looking up requests.", true);
    const row = snapshot?.all.get(id);
    if (!row) return note("No matching request in the current feed or recent history.", true);
    show(row);
  }

  // Public requests express intent. Sum funded orders separately and only
  // ever offer to review one entire, independently signed request at a time.
  function paintQuick() {
    quickSizing();
    const input = $("quickAmount");
    const paying = (side === "buy") === (unit === "BTC");
    const counter = unit === "QBQ" ? "BTC" : "QBQ";
    $("quickFrom").textContent = paying ? "You pay" : "You receive";
    $("quickTo").textContent = paying ? "You receive" : "You pay";
    $("quickUnit").textContent = unit;
    $("quickOther").textContent = "— " + counter;
    input.setAttribute("aria-label", $("quickFrom").textContent + " in " + unit);
    for (const btn of $("marketQuick").querySelectorAll("[data-unit]"))
      btn.setAttribute("aria-pressed", String(btn.dataset.unit === unit));
    const text = input.value.trim(), target = text ? parseUnits(text.replace(/^\./,"0."), 1) : null;
    const invalid = !!text && !target;
    input.setAttribute("aria-invalid", String(invalid));
    const summary = $("quickSummary"), results = $("quickResults");
    summary.replaceChildren();
    results.replaceChildren();
    summary.classList.toggle("problem", invalid);
    if (!ready()) {
      $("quickAvailable").textContent = $("quickFunded").textContent = "—";
      summary.append(field("No current availability. Refresh the market."));
      return;
    }
    const owner = identity(), at = marketTime();
    const found = suggest(snapshot.requests.filter(matchable), owner, side, unit, target, at);
    const funded = suggest(snapshot.orders.filter(matchable), owner, side, unit, null, at);
    const amount = (n, asset = unit) => Number.isSafeInteger(n)
      ? decimal(n).replace(/\.?0+$/, "") + " " + asset : "Unavailable";
    $("quickAvailable").textContent = amount(found.available);
    $("quickFunded").textContent = amount(funded.available);
    if (invalid) {
      summary.append(field("Enter a positive amount up to 21,000,000 with at most eight decimals."));
      return;
    }
    const { items, closest, exact, total, other } = found;
    const match = (row, above) => {
      const group = el("div", undefined, "mx-match");
      if (above) group.append(el("small", "Nearest whole request above your amount", "mx-over"));
      group.append(el("b", amount(row.qbq_qubits, "QBQ") + " for " + amount(row.btc_sats, "BTC")),
        field(pricing(row)), makerBadge(row), field(short(row.maker)), expiryLine(row),
        button(owner ? "Review match" : "View request", () => show(row, owner ? "match" : ""),
          above ? "secondary" : "primary", busy || hasPending()));
      results.append(group);
    };
    if (items.length) {
      const count = items.length;
      summary.append(el("b", !target ? "Best available requests" : exact
        ? count === 1 ? "Exact match" : "Exact amount across " + count + " requests"
        : "Within your amount"));
      if (exact) $("quickOther").textContent = amount(other, counter);
      if (!exact && (target || count > 1)) {
        const pay = paying ? amount(total) : amount(other, counter);
        const receive = paying ? amount(other, counter) : amount(total);
        summary.append(field("You pay " + pay + " · You receive " + receive));
      }
      const fx = quote();
      if (fx) {
        const dollars = usd(unit === "BTC" ? total : other, fx);
        if (dollars !== "—") summary.append(field("BTC total ≈ " + dollars));
      }
      summary.append(field(count > 1 ? "Review each whole request separately. No funds move." :
        "A match records interest only. No funds move."));
      for (const row of items) match(row, false);
    } else {
      summary.append(field(closest ? "No whole request fits this amount."
        : onlineOnly.checked ? "No matching online makers. Clear Online only to include unknown makers."
        : "No open requests from other " + (side === "buy" ? "sellers" : "buyers") + "."));
    }
    if (target && !exact && closest) match(closest, true);
    if (!items.length) results.append(button("Publish " + side + " request", () => {
      offer = side;
      if (target) {
        $("marketPublish").reset();
        $(unit === "QBQ" ? "marketQbq" : "marketBtc").value = decimal(target);
        updateRate();
      }
      select("publish");
    }, closest ? "secondary" : "primary", busy));
  }

  function render() {
    if (!active) return;
    status();
    paintPending();
    for (const btn of $("exchange").querySelectorAll("[data-market]")) {
      btn.setAttribute("aria-pressed", String(current === btn.dataset.market));
      btn.disabled = busy;
    }
    if (detail) { paintReview(); return; }
    publishSizing();
    if (current !== "book") quickSizing();
    if (current === "publish") updateRate();
    const at = marketTime(), live = ready();
    const requests = live ? book(snapshot.requests.filter(inBook), side, at) : [];
    const orders = live ? book(snapshot.orders.filter(inBook), side, at) : [];
    const all = live ? [...snapshot.all.values()].sort((a, b) => b.updated - a.updated) : [];
    const owner = identity();
    for (const [key, tab] of Object.entries({ marketBook:"book", marketPublish:"publish", marketMine:"mine", marketHistory:"history" }))
      $(key).hidden = tab !== current;
    for (const btn of $("exchange").querySelectorAll("[data-side]")) btn.setAttribute("aria-pressed", String(side === btn.dataset.side));
    for (const btn of $("exchange").querySelectorAll("[data-offer]")) btn.setAttribute("aria-pressed", String(offer === btn.dataset.offer));
    $("marketIdentity").replaceChildren(access());
    $("marketBody").classList.toggle("mx-needs-wallet", current === "publish" && !owner);
    $("marketQuick").hidden = current !== "book";
    if (current === "book") {
      $("marketRequests").replaceChildren(list("book", side === "buy" ? "Requests to sell" : "Requests to buy",
        requests, onlineOnly.checked ? "No online makers on this side. Clear Online only to show all requests."
          : "No open requests on this side. Publish the terms you want."));
      $("marketOrders").replaceChildren(list("orders", "Funded orders", orders,
        "No funded orders on this side. Requests above are indications of interest.", "order"));
      paintQuick();
    } else if (current === "mine") {
      $("marketMine").replaceChildren(owner ? list("mine", "My requests and matches", all.filter(r => mine(r, owner)),
        "No recent requests for this market ID.") : access());
      $("marketIdentity").hidden = !owner;
    } else if (current === "history") {
      const history = all.filter(r => !open(r, at));
      const refunds = box(el("h2", "Refunds"), field("Requests never lock funds, so there is nothing to refund here. Check any existing desktop contracts in their original wallet."),
        button("Link desktop wallet", () => go("link")));
      $("marketHistory").replaceChildren(
        list("trades", "Settled trades", live ? snapshot.trades : [], "No reported trades.", "trade"),
        list("history", "Request history", history, "No recent matches or closed requests."), refunds);
    }
    $("marketIdentity").hidden = current === "mine" && !owner;
  }

  function values() {
    return { qbq_qubits:parseUnits($("marketQbq").value, 100000), btc_sats:parseUnits($("marketBtc").value, 2000) };
  }
  // Preserve exact BTC through display rounding, unit changes and new quotes.
  function setTotalUnit(useUsd) {
    const fx = quote();
    if (useUsd === inUsd || (useUsd && !fx)) return;
    inUsd = useUsd;
    if (useUsd) {
      entryFx = fx;
      $("marketUsd").value = bitcoinToUsd(parseUnits($("marketBtc").value, 1), fx.cents);
    }
    updateRate();
    $(inUsd ? "marketUsd" : "marketBtc").focus();
  }
  function updateRate() {
    const row = values(), fx = quote(), dollars = $("marketUsd"), bitcoin = $("marketBtc");
    const amount = parseUnits(bitcoin.value, 1);
    $("offerQuantity").textContent = (offer === "sell" ? "You pay" : "You receive") + " · QBQ";
    $("offerTotal").textContent = (offer === "sell" ? "You receive" : "You pay") + (inUsd ? " · USD" : " · BTC");
    $("offerTotal").htmlFor = inUsd ? dollars.id : bitcoin.id;
    $("totalBtc").setAttribute("aria-pressed", String(!inUsd));
    $("totalUsd").setAttribute("aria-pressed", String(inUsd));
    $("totalUsd").disabled = !fx;
    dollars.hidden = dollars.disabled = !inUsd;
    bitcoin.hidden = bitcoin.disabled = inUsd;
    dollars.required = inUsd;
    dollars.readOnly = !fx;
    dollars.setAttribute("aria-invalid", String(!!dollars.value && !amount));
    $("tradeConversion").textContent = inUsd
      ? !fx ? "USD quote unavailable. Switch to BTC to keep the exact amount."
        : amount ? "Fixed " + decimal(amount) + " BTC · Entered at " + usd(100000000, entryFx) + "/BTC"
        : "Enter USD with up to two decimal places. The BTC amount stays fixed."
      : !fx ? "USD entry needs a fresh BTC/USD quote." : amount ? "≈ " + usd(amount, fx) + " USD" : "";
    $("marketPublish").querySelector(".primary").disabled = !ready() || busy || !identity() ||
      hasPending() || $("publishSizing").hasAttribute("aria-busy") || (inUsd && (!fx || !row.btc_sats));
    $("marketRate").textContent = (row.qbq_qubits && row.btc_sats ? pricing(row) :
      "Minimum 0.001 QBQ and 0.00002000 BTC. Use up to eight decimal places.") +
      (offer === "buy" ? " " + desktopOnly : "");
  }
  function pending(value) {
    pendingRecord = value;
    if (visible()) render();
  }
  function changed() {
    if (!active) return;
    resetReview();
    note();
    render();
  }
  function navigate(showMarket) {
    clearInterval(timer);
    clearTimeout(expiryTimer);
    resetReview();
    active = showMarket;
    if (!active) return;
    note();
    render();
    storage.get("marketPending").then(s => pending(s.marketPending));
    refresh();
    timer = setInterval(refresh, 15000);
  }
  for (const btn of $("exchange").querySelectorAll("[data-market]")) btn.onclick = () => select(btn.dataset.market);
  onlineOnly.onchange = () => { pages.book = pages.orders = 0; render(); };
  for (const btn of $("exchange").querySelectorAll("[data-side]")) btn.onclick = () => { side = btn.dataset.side; pages.book = pages.orders = 0; render(); };
  for (const btn of $("exchange").querySelectorAll("[data-offer]")) btn.onclick = () => { offer = btn.dataset.offer; render(); };
  $("marketRefresh").onclick = refresh;
  $("quickAmount").oninput = () => {
    entered[unit] = $("quickAmount").value;
    paintQuick();
  };
  for (const btn of $("marketQuick").querySelectorAll("[data-unit]")) btn.onclick = () => {
    unit = btn.dataset.unit;
    $("quickAmount").value = entered[unit];
    paintQuick();
    $("quickAmount").focus();
  };
  $("marketLookup").onsubmit = event => { event.preventDefault(); lookup(lookupId($("marketId").value)); };
  $("totalBtc").onclick = () => setTotalUnit(false);
  $("totalUsd").onclick = () => setTotalUnit(true);
  $("marketUsd").oninput = () => {
    entryFx = quote();
    const amount = usdToBitcoin($("marketUsd").value, entryFx?.cents);
    $("marketBtc").value = amount ? decimal(amount) : "";
  };
  $("marketPublish").onreset = () => { inUsd = false; entryFx = null; };
  $("marketPublish").oninput = event => { if (event.target.type !== "range") updateRate(); };
  $("marketPublish").onsubmit = event => {
    event.preventDefault();
    if ($("publishSizing").hasAttribute("aria-busy")) return;
    const amounts = values();
    if (!amounts.qbq_qubits || !amounts.btc_sats || (inUsd && !quote())) { updateRate(); return; }
    if (!ready() || !identity() || busy || hasPending()) return;
    const lifetime = requestLifetime(duration.value);
    if (!lifetime) return note("Choose an expiry between 1 hour and 30 days.", true);
    show({ ...amounts, side:offer, maker:identity(), taker:null, hours:lifetime / 3600,
      expires:now() + lifetime }, "publish");
  };
  document.addEventListener("visibilitychange", () => {
    if (!active) return;
    if (document.hidden) resetReview();
    else { render(); refresh(); }
  });
  window.addEventListener("pagehide", resetReview);
  return { navigate, changed, pending };
}
