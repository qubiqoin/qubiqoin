import { readFx, usd } from "./market-math.mjs";
/* Bitcoin-only UI. A new controller is created on wallet, chain or
   account change. Only the wallet server contacts Bitcoin providers. */
const MAX_SATS = 21_000_000 * 100_000_000;
const btc = n => (n / 100_000_000).toFixed(8) + " BTC";
const number = n => Number.isSafeInteger(n) && n >= 0 && n <= MAX_SATS;
const interval = core => core ? 10_000 : 15_000;

// These figures describe local request capacity. A relay entry can never
// change a coin balance or stand in for a verified deposit.
export function requestFigures(item, currentFunds, symbol, quote = null) {
  if (!item || typeof item.used !== "bigint" || item.used <= 0n ||
      !["BTC", "QBQ"].includes(symbol) || item.side !== (symbol === "BTC" ? "buy" : "sell"))
    return null;
  const format = units => (units / 100_000_000n) + "." +
    (units % 100_000_000n).toString().padStart(8,"0") + " " + symbol;
  const fresh = number(currentFunds) && item.spendable === currentFunds;
  const remaining = fresh && item.used < BigInt(currentFunds) ? currentFunds - Number(item.used) : 0;
  const valid = fresh && item.left === remaining;
  return {
    requested:format(item.used),
    available:valid ? format(BigInt(remaining)) : "—",
    value:valid && symbol === "BTC" && readFx(quote) ? "≈ " + usd(remaining,quote) : "",
    short:fresh && item.used > BigInt(currentFunds)
  };
}

export function requestBreakdown({h, setText}, symbol) {
  const buy = symbol === "BTC";
  const used = h("b"), left = h("b"), estimate = h("span");
  const root = h("div", {class:"request-breakdown " + (buy ? "btc" : "qbq") + "-allocation",hidden:true},
    h("div",null,h("span",null,buy ? "Buy requests" : "Sell requests"),used),
    h("div",null,h("span",null,"For new requests"),left,estimate),
    h("small",null,"0 " + symbol + " locked by requests"));
  return {root, update(item, funds, quote) {
    const data = requestFigures(item,funds,symbol,quote);
    root.hidden = !data;
    root.classList.toggle("is-short", !!data?.short);
    setText(used,data?.requested || "");
    setText(left,data?.available || "");
    setText(estimate,data?.value || "");
    estimate.hidden = !data?.value;
  }};
}

export function refreshDelay(core, failures) {
  return Math.min(300_000, interval(core) * 2 ** Math.min(5, failures));
}

function checkChain(result, expected) {
  if (!["bitcoin", "regtest"].includes(expected) || result?.network !== expected)
    throw new Error("Wrong Bitcoin network. Reopen the correct account.");
}

// The local server derives the built-in P2WPKH address, or verifies
// ownership and network of a new bech32 address from Bitcoin Core.
export function depositUri(result, expected, previous = "") {
  checkChain(result, expected);
  const address = result.address;
  const prefix = expected === "bitcoin" ? "bc1q" : "bcrt1q";
  if (typeof address !== "string" || !address.startsWith(prefix) ||
      !/^[023456789acdefghjklmnpqrstuvwxyz]{38}$/.test(address.slice(prefix.length)) ||
      (previous && address !== previous))
    throw new Error("Unexpected Bitcoin address. Reopen the account and check the network.");
  return "bitcoin:" + address;
}

export function checkedBalance(result, expected, core, address) {
  checkChain(result, expected);
  if (!core) depositUri(result, expected, address);
  if (!number(result.sats) || !number(result.pending) || result.sats + result.pending > MAX_SATS)
    throw new Error("The balance response was incomplete or invalid.");
  return { sats:result.sats, pending:result.pending };
}

export function bitcoinAccount(c, root, { wallet, network, core, onBalance, toggle, showBitcoinReview, psbt }) {
  const { api, h, button, icon, notice, field, hashbox, paired, state, setText } = c;
  const expected = network === "mainnet" ? "bitcoin" : network === "devnet" && core ? "regtest" : null;
  const chain = expected === "regtest" ? "Regtest" : "Bitcoin mainnet";
  const provider = core ? "Bitcoin Core" : "Blockstream";
  const panel = (title, ic, ...body) => h("div", { class:"card" }, h("h3", null, icon(ic), title), body);
  const text = label => h("p", { class:"muted", text:label });
  const input = (placeholder, attrs = {}) => h("input", { type:"text", autocomplete:"off", spellcheck:"false", placeholder, ...attrs });
  let disposed = false, operation = false, saving = false, checking = false;
  let requestBudget = null;
  let balance = null, address = "", inlineAddress = "", error = "", saveError = "", deposit = null;
  let failures = 0, due = 0, wasLive = false, paused = false;
  const current = () => !disposed && !!expected && state()?.unlocked && state().active === wallet &&
    state().wallet?.id === wallet && state().app.network === network;
  const enabled = () => core || state()?.wallet?.bitcoin_live === true;
  const backedUp = () => core || state()?.wallet?.backup_confirmed === true;
  const live = () => backedUp() && enabled() && !paused && !saving;
  const shown = node => node?.isConnected && !node.closest("[hidden]");
  const visible = () => current() && !document.hidden && (shown(root) || shown(exchange) || shown(quick)) &&
    (document.getElementById("modal").hidden || !!deposit?.root.isConnected ||
      (!core && !!document.querySelector("#modal:not([hidden]) .qx-buy-password")));
  const call = (op, data = {}) => api("/api/bitcoin/" + (core ? "" : "account-") + op,
    core ? data : { ...data, wallet });
  const privacy = "Balance checks and payments share this public Bitcoin address and your IP with Blockstream. " +
    "Live checks run every 15 seconds while Bitcoin, Exchanger or Quick Swap is visible. This choice is saved for this wallet.";
  const to = input("Bitcoin address"), amount = input("0.00000000", { inputmode:"decimal" });
  const fee = input("2", { type:"number", min:1, max:100, step:1, inputmode:"numeric", value:"2" });

  function statusBox(compact = false) {
    const metric = label => h("div", { class:"market-metric" }, h("small", { text:label }), h("strong", { text:"—" }));
    const budget = network === "mainnet" && !paired && !core ? requestBreakdown(c, "BTC") : null;
    const usdValue = h("small", { class:"btc-usd" });
    const confirmed = metric(core ? "Trusted" : "Confirmed");
    const pending = metric(core ? "Untrusted pending" : "Pending");
    const freshness = h("p", { class:"btc-fresh", role:"status" });
    const details = h("p", { class:"btc-error", hidden:true });
    const refresh = button(compact ? "" : "Refresh balance", { icon:"refresh", small:compact, title:"Refresh balance", on:() => check(true) });
    refresh.setAttribute("aria-label", "Refresh balance");
    const liveButton = core ? null : button("Enable live balance", { small:compact, on:savePreference });
    const privacyLine = h("small", { class:"btc-privacy muted" });
    const add = compact && addBitcoin();
    const send = compact && !paired && button("Send Bitcoin", { small:true, icon:"send", on:() => c.go("bitcoin") });
    const amountValue = confirmed.lastElementChild;
    if (compact) {
      const label = core ? "Trusted Bitcoin Core balance" : "Confirmed Bitcoin balance";
      confirmed.setAttribute("aria-label", label);
      confirmed.title = label;
      confirmed.replaceChildren(h("small",{class:"btc-wallet-caption"},core ? "Bitcoin Core · Separate account" : "Bitcoin · Confirmed balance"),
        h("div", { class:"btc-line" }, icon("btc"), amountValue,usdValue));
    }
    const element = compact ? h("div", { class:"btc-summary btc-inline-bar" },
      h("div", { class:"btc-inline-content" },
        h("div", { class:"btc-totals" }, confirmed, pending),
        budget?.root || null,
        h("div", { class:"btc-controls" }, freshness, liveButton, core ? null : refresh),
        privacyLine, details),
      paired ? null : h("div", { class:"btc-inline-actions" }, add, send))
      : h("div", { class:"btc-summary" },
      h("div", { class:"btc-totals" }, confirmed, pending), usdValue, budget?.root || null, freshness, details,
      h("div", { class:"cluster" }, liveButton, refresh),
      h("small", { class:"muted", text:core
        ? "Local Core wallet totals, including trusted change. Automatic checks every 10 seconds while this account is visible."
        : privacy }));
    function paint(now) {
      const quote = readFx(fx);
      usdValue.hidden = !quote || (compact && !balance);
      setText(usdValue, quote && balance ? (compact ? "" : core ? "Trusted " : "Confirmed ") + "≈ " + usd(balance.sats,quote) +
        (compact ? " USD" : " USD at " + new Date(quote.at * 1000).toLocaleTimeString()) : quote ? "Bitcoin · ≈ " + usd(100000000,quote) + " USD / BTC" : "");
      setText(amountValue, balance ? btc(balance.sats) : compact ? "— BTC" : "—");
      pending.hidden = compact && !balance?.pending;
      setText(pending.lastElementChild, pending.hidden ? "" : balance ? btc(balance.pending) : "—");
      const last = balance ? (compact ? new Date(balance.checked).toLocaleTimeString() : new Date(balance.checked).toLocaleString()) : "";
      const age = balance ? now - balance.checked : Infinity;
      const stale = balance && (error || age < 0 || age >= 2 * interval(core));
      budget?.update(requestBudget,stale ? null : balance?.sats,quote);
      const message = checking ? "Checking " + provider + "…"
        : stale ? "Last known balance · " + last
        : balance ? "Checked " + last
        : error ? "Balance unavailable" : "Balance not checked";
      const next = live() && failures && due > now ? " · Retrying in " + Math.ceil((due - now) / 1000) + "s" : "";
      setText(freshness, message + (checking ? "" : next || (live() ? " · Live" : " · Manual")));
      if (compact) {
        freshness.title = balance ? new Date(balance.checked).toLocaleString() : message;
        privacyLine.hidden = live() && !core;
        refresh.title = "Refresh balance · Shares your Bitcoin address and IP with Blockstream";
        setText(privacyLine, !backedUp() ? "Confirm your recovery backup in Security to use Bitcoin."
          : core ? "Requests use built-in Bitcoin. Switch accounts in Bitcoin to check that balance."
          : "Checks share your address and IP with Blockstream · Live every 15s");
        if (add) add.disabled = operation || !backedUp();
        if (send) send.disabled = operation || !backedUp();
      }
      element.dataset.state = stale || error || saveError ? "stale" : live() ? "live" : "idle";
      details.hidden = !(error || saveError);
      setText(details, [saveError, error].filter(Boolean).join(" "));
      refresh.disabled = checking || operation || saving || !backedUp();
      if (liveButton) {
        setText(liveButton.lastElementChild, enabled() ? "Stop live balance" : "Enable live balance");
        liveButton.disabled = saving || (!enabled() && !backedUp());
        liveButton.classList.toggle("btn-primary", !compact && !enabled());
      }
    }
    return { root:element, paint };
  }
  let fx = null;
  const addBitcoin = () => paired ? null : button("Add Bitcoin", { icon:"receive", kind:"btn-primary", on:() => receive() });
  const main = statusBox();
  const trade = network === "mainnet" ? statusBox(true) : null;
  const swap = network === "mainnet" ? statusBox(true) : null;
  const exchange = trade?.root, quick = swap?.root;
  const inline = h("code", { class:"btc-address", hidden:true });
  const reveal = button(core ? "Get Core address" : "Show address", { small:true, icon:"receive", on:() => receive("inline") });
  const copy = button("Copy", { small:true, icon:"copy", on:btn => {
    if (current() && backedUp() && !paired && shown(shortcuts) && inlineAddress)
      return c.copyChecked(inlineAddress, btn);
  } });
  const showQr = button("QR", { small:true, title:"Bitcoin deposit QR code", on:() => receive("qr") });
  const hint = h("small", { class:"muted" });
  const shortcuts = network === "mainnet" && !paired ? h("div", { class:"card btc-shortcuts" },
    h("div", { class:"btc-shortcut-head" }, h("b", null, icon("btc"), core ? "Bitcoin Core" : "Bitcoin"),
      reveal, copy, showQr), inline, hint) : null;
  const review = button(core ? "Prepare PSBT" : "Review payment", { icon:"send", kind:"btn-primary", on:reviewPayment });

  function paint() {
    if (!current()) return;
    const now = Date.now();
    main.paint(now);
    trade?.paint(now);
    swap?.paint(now);
    deposit?.paint(now);
    review.disabled = operation || !backedUp() || (!core && checking);
    if (shortcuts) {
      if (!backedUp()) inlineAddress = "";
      reveal.hidden = !!inlineAddress;
      inline.hidden = copy.hidden = showQr.hidden = !inlineAddress;
      reveal.disabled = copy.disabled = showQr.disabled = operation || !backedUp();
      setText(inline, inlineAddress);
      setText(hint, !backedUp() ? "Confirm your recovery backup in Security first."
        : inlineAddress ? "Bitcoin mainnet only. Verify the full address before sending."
        : core ? "Request a new address from your local Bitcoin Core wallet."
        : "Show your fixed mainnet address offline. Reuse links payments.");
    }
  }

  async function savePreference() {
    if (!current() || core || saving || (!enabled() && !backedUp())) return;
    const desired = !enabled();
    saving = true;
    paused = true;
    saveError = "";
    paint();
    try {
      const saved = await call("live", { enabled:desired });
      if (!current()) return;
      if (saved.wallet !== wallet || saved.enabled !== desired) throw new Error();
      await c.refreshNow();
      if (!current()) return;
      if (enabled() !== desired) throw new Error();
      paused = false;
      if (!desired) onBalance(null);
      failures = due = 0;
    } catch {
      // A failed Stop must halt this view even if disk persistence failed.
      saveError = "Live checks are paused here. Could not verify the saved preference. Try again before leaving this wallet.";
    } finally {
      saving = false;
      tick();
    }
  }

  // A poll never replaces the form or modal. A late answer cannot populate
  // a different wallet, a different network, or a different Bitcoin mode.
  async function check(manual) {
    if (!current() || !backedUp() || operation || checking || saving || (!manual && !live())) return;
    checking = true;
    paint();
    try {
      const result = await call(core || manual ? "status" : "poll");
      if (!current()) return;
      const valid = checkedBalance(result, expected, core, address);
      if (!core) address = result.address;
      balance = { ...valid, checked:Date.now() };
      failures = 0;
      error = "";
      onBalance(balance);
    } catch (e) {
      if (!current()) return;
      failures++;
      error = e.message || "Could not check the Bitcoin balance.";
      onBalance(balance ? { ...balance, stale:true } : null);
    } finally {
      checking = false;
      due = Date.now() + refreshDelay(core, failures);
      paint();
    }
  }

  function tick() {
    if (!current()) return;
    const active = live();
    if (active && !wasLive) due = failures = 0;
    wasLive = active;
    paint();
    if (active && !checking && !operation && Date.now() >= due && visible()) check(false);
  }

  async function receive(mode = "deposit") {
    const fromShortcut = mode !== "deposit";
    if (!current() || paired || operation || (fromShortcut && !shown(shortcuts))) return;
    if (!backedUp()) throw new Error("Confirm your recovery backup in Security before using Bitcoin.");
    operation = true;
    paint();
    try {
      // Reuse the address the user just inspected. Another Core receive call
      // would allocate a different address, leaving the QR and copy out of sync.
      const account = mode === "qr" ? { network:expected, address:inlineAddress } : await call("receive");
      if (!current() || !backedUp() || !visible() || (fromShortcut && !shown(shortcuts))) return;
      const uri = depositUri(account, expected, core ? "" : address);
      if (!core) address = account.address;
      if (mode === "inline" || shown(shortcuts)) inlineAddress = account.address;
      if (mode === "inline") return;
      const qr = h("div", { class:"btc-qr", role:"group", "aria-label":"Bitcoin deposit" });
      const draw = async () => {
        qr.replaceChildren(text("Preparing QR code…"));
        try {
          const matrix = await api("/api/qr?d=" + encodeURIComponent(uri));
          if (!current() || !qr.isConnected) return;
          const side = matrix.size;
          if (!Number.isInteger(side) || side < 21 || side > 177 || matrix.rows?.length !== side ||
              !matrix.rows.every(row => row.length === side && /^[01]+$/.test(row))) throw new Error();
          const svg = c.drawQr(matrix);
          // Quiet zone on all sides, in modules rather than CSS pixels.
          svg.setAttribute("viewBox", "-4 -4 " + (side + 8) + " " + (side + 8));
          svg.setAttribute("aria-label", chain + " deposit QR code");
          qr.replaceChildren(svg);
        } catch {
          if (current() && qr.isConnected)
            qr.replaceChildren(text("QR unavailable. Copy the address below."), button("Retry QR", { on:draw }));
        }
      };
      const summary = statusBox();
      c.openModal({
        title:"Receive Bitcoin · " + (core ? "Bitcoin Core · " : "") + (expected === "regtest" ? "Regtest" : "Mainnet"),
        wide:true,
        body:[
          h("div", { class:"btc-deposit" }, qr,
            h("div", { class:"stack-sm" },
              h("b", { text:core ? "Bitcoin Core wallet" : state().wallet.name }),
              text(expected === "regtest" ? "Only send regtest coins." : "Send BTC on Bitcoin mainnet only."),
              hashbox(account.address, "Copy address"),
              text("Scan with a Bitcoin wallet and verify the full address before sending."))),
          summary.root,
          core ? text("This address belongs to Bitcoin Core. Keep its backup separately.")
            : text("The address works offline. Your QUBIQOIN recovery words restore this fixed address. Reuse links payments. Balances cover the whole Bitcoin account.")
        ],
        actions:[button("Close", { on:c.closeModal })],
        onClose:() => { if (deposit === summary) deposit = null; }
      });
      deposit = summary;
      paint();
      await draw();
    } finally {
      operation = false;
      tick();
    }
  }

  async function reviewPayment() {
    if (!current() || operation || (!core && checking)) return;
    operation = true;
    paint();
    try {
      const request = { address:to.value.trim(), amount:amount.value.trim() };
      if (core) {
        const result = await call("psbt", request);
        if (current()) psbt(result);
      } else {
        const rate = Number(fee.value);
        if (!Number.isInteger(rate) || rate < 1 || rate > 100) throw new Error("Use a whole fee rate from 1 to 100 sat/vB.");
        const result = await call("review", { ...request, rate });
        if (current()) showBitcoinReview(result, wallet);
      }
    } finally {
      operation = false;
      paint();
    }
  }

  if (!expected) root.replaceChildren(notice("warn", "Bitcoin unavailable", "Select a supported network."));
  else root.replaceChildren(
    panel(core ? "Bitcoin Core" : "Bitcoin · Built-in account", "btc",
      h("div", { class:"btc-head" }, h("b", { text:chain }), addBitcoin()),
      main.root),
    paired ? text("Use the desktop window for addresses and payments.") : panel("Send Bitcoin", "send",
      field("Recipient", to), field("BTC amount", amount), core
        ? text("Prepare an unsigned PSBT at 2 sat/vB. Review and sign separately in Bitcoin Core.")
        : field("Fee rate · sat/vB", fee, "1–100 sat/vB. Only confirmed funds are available."), review),
    panel(core ? "Local connection" : "Account and backup", "node",
      text(core ? "Connect a synchronized local Bitcoin Core wallet named qubiqoin. Keep its backup separately. The built-in account has a different address and balance."
        : "One native SegWit address per wallet. Keep your recovery words safe. Existing Bitcoin Core funds stay in that separate wallet."),
      paired || network !== "mainnet" ? null : button(core ? "Use built-in Bitcoin" : "Use Bitcoin Core", { on:toggle })));
  return {
    tick, current, exchange, quick, shortcuts,
    setFx(value) { fx = value; paint(); },
    setRequestBudget(item) {
      if (!current() || core || paired) return;
      if ((requestBudget?.used ?? 0n) === (item?.used ?? 0n) &&
          requestBudget?.left === item?.left && requestBudget?.spendable === item?.spendable) return;
      requestBudget = item;
      paint();
    },
    afterSend() {
      to.value = amount.value = "";
      balance = null;
      error = "";
      failures = due = 0;
      onBalance(null);
      paint();
    },
    dispose() {
      disposed = true;
      if (deposit?.root.isConnected) c.closeModal();
      balance = deposit = requestBudget = null;
      address = inlineAddress = "";
      inline.textContent = "";
      if (shortcuts) shortcuts.replaceChildren();
    }
  };
}
