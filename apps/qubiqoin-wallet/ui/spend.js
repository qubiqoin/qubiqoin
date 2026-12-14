/* QUBIQOIN Wallet: the parts of Send and Receive that are more than a form field: the fee
   control, coin control, and the list of addresses with their labels and balances.

   Built with the helpers of app.js (passed in as `c`). All text goes into the document as text
   nodes. Amounts are integers of qubit; sizes and fees follow wallet-core's arithmetic. */

/* ceil(size * rate / 1000): the fee of `size` bytes at `rate` qubit per 1000 bytes. */
export const feeFor = (size, rate) => Math.ceil((size * rate) / 1000);

export const MAX_RECIPIENTS = 1000;

function qubits(text, where) {
  const m = /^([0-9]{1,8})(?:\.([0-9]{1,8}))?$/.exec(text);
  const n = m ? Number(m[1]) * 1e8 + Number((m[2] || "").padEnd(8, "0")) : 0;
  if (!Number.isSafeInteger(n) || n < 1) throw new Error(where + " needs a positive amount with up to 8 decimal places.");
  return n;
}

export function splitAmounts(total, count) {
  const n = qubits(total.trim(), "The total");
  if (!Number.isInteger(count) || count < 2 || count > MAX_RECIPIENTS) throw new Error("Use 2 to 1,000 recipients.");
  if (n < count) throw new Error("The total is too small to divide.");
  const each = Math.floor(n / count), extra = n % count;
  return Array.from({ length: count }, (_, i) => {
    const v = each + (i < extra ? 1 : 0);
    return Math.floor(v / 1e8) + "." + String(v % 1e8).padStart(8, "0");
  });
}

// Simple two-column text. Keep amounts decimal until the core validates
// supply, available funds, resolved addresses, size, fees and dust.
export function parseSplitList(text, total = null) {
  const recipients = [], seen = new Set();
  let sum = 0;
  for (const [i, line] of text.split(/\r\n?|\n/).entries()) {
    const s = line.trim();
    if (!s) continue;
    if (recipients.length === MAX_RECIPIENTS) throw new Error("Use at most 1,000 recipients per payment.");
    const match = /^([^\s,]{1,128})(?:(?:\s*,\s*|\s+)([^\s,]+))?$/.exec(s);
    const where = "Line " + (i + 1);
    if (!match) throw new Error(where + " needs one address and one amount.");
    const [, address, amount] = match;
    if (seen.has(address.toLowerCase())) throw new Error(where + " repeats a recipient.");
    seen.add(address.toLowerCase());
    if (total === null || amount !== undefined) {
      sum += qubits(amount || "", where);
      if (!Number.isSafeInteger(sum)) throw new Error("The total is too large.");
    }
    recipients.push({ address, amount });
  }
  if (recipients.length < 2) throw new Error("Add at least two recipients.");
  if (total !== null) {
    const amounts = splitAmounts(total, recipients.length);
    recipients.forEach((r, i) => { r.amount = amounts[i]; });
  }
  return recipients;
}

/* Bytes of a payment with `inputs` single-owner inputs and one or two outputs. */
export const paymentSize = (o, inputs, change) => 6 + inputs * o.input_bytes + (change ? 2 : 1) * o.output_bytes;

/* The coins a payment of `amount` takes at `rate`, chosen as wallet-core chooses: confirmed coins
   alone first, largest first, and all coins only when they do not suffice. `picked` (a Set of
   outpoints) means exactly those. Returns { inputs, change, enough }. */
export function estimateInputs(o, coins, amount, rate, picked) {
  const usable = coins.filter((x) => x.spendable);
  const dust = Math.max(o.dust_floor, feeFor(o.input_bytes, rate));
  const fits = (list) => {
    let have = 0, n = 0;
    for (const x of list) {
      n++; have += x.value;
      if (have >= amount + feeFor(paymentSize(o, n, false), rate)) return { n, have };
    }
    return null;
  };
  const shape = (n, have) => {
    const surplus = have - amount - feeFor(paymentSize(o, n, false), rate);
    const extra = feeFor(paymentSize(o, n, true), rate) - feeFor(paymentSize(o, n, false), rate);
    return { inputs: n, change: surplus >= extra + dust, enough: surplus >= 0 };
  };
  if (picked && picked.size) {
    const chosen = usable.filter((x) => picked.has(x.outpoint));
    return shape(chosen.length, chosen.reduce((s, x) => s + x.value, 0));
  }
  const desc = (list) => [...list].sort((a, b) => b.value - a.value);
  const first = fits(desc(usable.filter((x) => x.confirmed))) || fits(desc(usable));
  if (first) return shape(first.n, first.have);
  return { inputs: Math.max(1, usable.length), change: false, enough: false };
}

function minutes(m) {
  if (m < 60) return m + " min";
  const hrs = Math.floor(m / 60), rest = m % 60;
  return hrs + " h" + (rest ? " " + rest + " min" : "");
}

/* What a payment at step `st` waits for, in words. */
export function waitWords(o, st, int, bytes) {
  const perBlock = Math.max(1, Math.round((o.block_secs || 60) / 60));
  if (!o.pool) return { speed: "unknown", head: "No time estimate", text: "Your node's memory pool could not be read, so the wallet cannot say how long a payment waits." };
  const text = o.pool.count ? int(o.pool.count) + " pending at this node. " +
    (st.upper_bound ? "Partial data." : bytes(st.bytes_ahead) + " at this rate or above.") : "Your node’s mempool is empty.";
  if (st.blocks <= 1) return { speed: "fast", head: "Estimate · about " + perBlock + " min", text };
  const m = Math.round((st.secs || st.blocks * 60) / 60);
  return { speed: st.blocks <= 6 ? "medium" : "slow", head: "Estimate · about " + minutes(m) + " (" + int(st.blocks) + " blocks)", text };
}

export function feeModes(c, prefix, onSelect) {
  const { h, setText, int } = c;
  const button = (suffix, label, express) => h("button", { class: "btn btn-sm", type: "button",
    id: prefix + suffix, text: label, disabled: true, "aria-pressed": "false", on: { click: () => onSelect(express) } });
  const standard = button("Standard", "Standard", false), fast = button("Express", "Q-Express", true);
  const note = h("small", { class: "field-hint" });
  const root = h("div", { class: "fee-choice" },
    h("div", { class: "cluster", role: "group", "aria-label": "Fee preference" }, standard, fast), note);
  function update(rates, current, express) {
    standard.disabled = !rates?.normal;
    fast.disabled = !rates?.express;
    standard.setAttribute("aria-pressed", String(!express && current === rates?.normal));
    fast.setAttribute("aria-pressed", String(express && !fast.disabled));
    setText(note, !rates ? "Waiting for fee estimates." : fast.disabled
      ? "Q-Express is unavailable within the current fee limits."
      : "Q-Express · " + int(rates.express) + " qubits/kB. A higher fee may improve block priority. Both modes support live detection. Neither guarantees a confirmation time.");
  }
  return { root, update };
}

/* The fee control: a slider over the node's fee steps with a minus and a plus button, the fee in
   QBQ for the payment as typed, and the expected wait. `onChange(rate)` after every change. */
export function feeControl(c, onChange) {
  const { h, setText, qbq, int, bytes } = c;
  let o = null, steps = [], idx = 0, size = null, sizeNote = "";
  let express = false;
  const modes = feeModes(c, "fee", (fast) => {
    const wanted = fast ? o.rates.express : o.rates.normal;
    const i = steps.findIndex(s => s.rate === wanted);
    if (i >= 0) select(i, fast);
  });
  const label = h("span", { class: "field-label", id: "feeLabel", text: "Network fee" });
  const feeOut = h("output", { class: "feectl-fee", id: "feeOut", for: "feeRange" });
  const range = h("input", { type: "range", class: "feectl-range", id: "feeRange", min: "0", max: "0", step: "1", value: "0", "aria-labelledby": "feeLabel", disabled: true });
  const down = h("button", { type: "button", class: "feectl-step", id: "feeDown", "aria-label": "Lower fee", title: "Lower fee", "aria-controls": "feeRange", text: "\u2212" });
  const up = h("button", { type: "button", class: "feectl-step", id: "feeUp", "aria-label": "Higher fee", title: "Higher fee", "aria-controls": "feeRange", text: "+" });
  const marks = h("div", { class: "feectl-marks", "aria-hidden": "true" });
  const etaHead = h("b", { id: "feeEtaHead" });
  const rateText = h("span", { class: "faint", id: "feeRateText" });
  const eta = h("div", { class: "feectl-eta", id: "feeEta", "aria-live": "polite" }, h("span", { class: "feectl-dot", "aria-hidden": "true" }), etaHead, rateText);
  const note = h("div", { class: "field-hint", id: "feeNote", text: "Fee suggestions come from your node." });
  const root = h("div", { class: "feectl", role: "group", "aria-labelledby": "feeLabel" },
    h("div", { class: "feectl-head" }, label, feeOut),
    modes.root,
    h("div", { class: "feectl-row" }, down, h("div", { class: "feectl-track" }, range, marks), up),
    eta, note);

  const rate = () => (steps[idx] ? steps[idx].rate : 0);
  function render() {
    modes.update(o?.rates, rate(), express);
    if (!o || !steps.length) { range.disabled = true; down.disabled = up.disabled = true; return; }
    const st = steps[idx], n = steps.length;
    range.disabled = n < 2;
    range.max = String(n - 1);
    range.value = String(idx);
    down.disabled = idx === 0;
    up.disabled = idx === n - 1;
    root.style.setProperty("--pct", (n > 1 ? (idx / (n - 1)) * 100 : 0) + "%");
    const w = waitWords(o, st, int, bytes);
    eta.dataset.speed = w.speed;
    setText(etaHead, w.head);
    setText(rateText, " \u00b7 " + int(st.rate) + " qubit per 1000 bytes" + (st.mark ? " (" + { low: "the node's estimate for about a day", normal: "the node's estimate for about six blocks", high: "the node's estimate for the next block" }[st.mark] + ")" : ""));
    const fee = size ? feeFor(size, st.rate) : null;
    setText(feeOut, fee === null ? "" : qbq(fee) + " QBQ");
    setText(note, w.text + (fee === null ? "" : " The fee is for " + sizeNote + "; the review shows the exact one.")
      + " Lowest rate your node relays: " + int(o.min_relay) + ". Ceiling for the fee of one transaction: " + qbq(o.fee_ceiling) + " QBQ.");
    range.setAttribute("aria-valuetext", int(st.rate) + " qubit per 1000 bytes" + (fee === null ? "" : ", fee " + qbq(fee) + " QBQ") + ", " + w.head);
  }
  function select(i, fast = false) {
    const j = Math.max(0, Math.min(steps.length - 1, i));
    if (j === idx && range.value === String(j) && express === fast) return;
    express = fast;
    idx = j;
    render();
    onChange(rate());
  }
  range.addEventListener("input", () => select(Number(range.value)));
  down.addEventListener("click", () => select(idx - 1));
  up.addEventListener("click", () => select(idx + 1));

  return {
    root,
    rate,
    express: () => express,
    /* New answers from the node. The chosen rate stays where it was if it is still a step;
       otherwise the nearest step below it, and the node's six-block estimate the first time. */
    setOptions(opts) {
      const before = rate();
      o = opts;
      steps = (opts && opts.steps) || [];
      express = express && before === opts?.rates?.express;
      if (!steps.length) { render(); return; }
      if (before) {
        let best = 0;
        steps.forEach((s, i) => { if (s.rate <= before) best = i; });
        idx = best;
      } else {
        const normal = steps.findIndex((s) => s.rate === opts.rates.normal);
        idx = normal >= 0 ? normal : 0;
      }
      // One word per step; estimates that fall on one step show the fastest. Positioned through
      // the CSSOM: the page's policy allows no style attribute.
      const r = opts.rates || {};
      const one = r.low === r.normal && r.normal === r.high;
      const words = one ? { low: "Node's estimate", normal: "Node's estimate", high: "Node's estimate" } : { low: "Low", normal: "Normal", high: "Fast" };
      marks.replaceChildren(...steps.flatMap((s, i) => {
        if (!s.mark) return [];
        const m = h("span", { class: "feectl-mark", text: words[s.mark] });
        const pct = steps.length > 1 ? (i / (steps.length - 1)) * 100 : 0;
        m.style.left = pct + "%";
        // At either end the word starts or ends at the thumb, so it is not cut off.
        m.style.transform = pct < 12 ? "translateX(-11px)" : pct > 88 ? "translateX(calc(-100% + 11px))" : "translateX(-50%)";
        return [m];
      }));
      render();
    },
    /* The size the fee is shown for, and the words for it. */
    setSize(bytesOfTx, words) { size = bytesOfTx; sizeNote = words; render(); },
    error(text) { o = null; steps = []; setText(note, text); setText(etaHead, ""); setText(rateText, ""); setText(feeOut, ""); render(); },
  };
}

function addressTitle(x) {
  const n = x.index === null || x.index === undefined ? "" : " " + (x.index + 1);
  if (x.label) return x.label;
  return { receive: "Receiving address" + n, change: "Change address" + n, mining: "Mining address" }[x.kind] || "Address";
}

/* Coin control: the coins a payment may spend, by address. Nothing ticked means automatic.
   `picked` is a Set of outpoints shared with the Send form; `onChange()` after every change. */
export function coinControl(c, picked, onChange) {
  const { h, icon, qbq, int, setText, put } = c;
  const expanded = new Set();
  let coins = [];
  const summary = h("p", { class: "coinctl-summary", id: "coinSummary", "aria-live": "polite" });
  const list = h("div", { class: "coinctl-list", id: "coinList" });
  const clear = h("button", { type: "button", class: "linkbtn", id: "coinClear", text: "Back to automatic", hidden: true });
  const root = h("details", { class: "adv coinctl", id: "coinCtl" },
    h("summary", null, icon("chevron"), "Coin control (advanced)"),
    h("div", { class: "stack" },
      h("p", { class: "muted", text: "Your balance is a set of separate coins (the UTXO model, as in Bitcoin). The wallet normally picks them itself: as few as possible, which keeps the fee low and does not link more of your addresses on the public ledger than needed." }),
      h("div", { class: "cluster" }, summary, clear),
      list,
      h("p", { class: "faint", text: "Change always goes to a fresh change address of this wallet. Every coin spent adds about 37 kB and one signature." })));
  clear.addEventListener("click", () => { picked.clear(); render(true); onChange(); });

  function groups() {
    const by = new Map();
    for (const x of coins) {
      const g = by.get(x.address) || { address: x.address, label: x.label, kind: x.kind, index: x.index, coins: [] };
      g.coins.push(x);
      by.set(x.address, g);
    }
    return [...by.values()].map((g) => ({ ...g, total: g.coins.reduce((s, x) => s + x.value, 0), pending: g.coins.filter((x) => !x.confirmed).reduce((s, x) => s + x.value, 0) }))
      .sort((a, b) => b.total - a.total);
  }
  function describe(x) {
    if (x.confirmed) return (x.reward ? "Mining payout, block " : "Block ") + int(x.height);
    const chain = x.depth > 1 ? " (" + x.depth + " unconfirmed in a row)" : "";
    return x.spendable ? "Pending change available now" + chain : "Unavailable until the node verifies the payment chain and relay limits allow another spend" + chain;
  }
  function render(force) {
    if (force) list._memo = null;
    for (const k of [...picked]) if (!coins.some((x) => x.outpoint === k && x.spendable)) picked.delete(k);
    const chosen = coins.filter((x) => picked.has(x.outpoint));
    const addrs = new Set(chosen.map((x) => x.address));
    setText(summary, chosen.length
      ? "Spends exactly " + chosen.length + (chosen.length === 1 ? " coin" : " coins") + " from " + addrs.size + (addrs.size === 1 ? " address" : " addresses") + ": " + qbq(chosen.reduce((s, x) => s + x.value, 0)) + " QBQ."
      : "Automatic: the wallet chooses.");
    clear.hidden = !chosen.length;
    put(list, [coins, [...picked].sort(), [...expanded].sort()], () => {
      if (!coins.length) return [h("p", { class: "faint", text: "No coin can be spent now." })];
      return groups().map((g, gi) => {
        const usable = g.coins.filter((x) => x.spendable);
        const on = usable.filter((x) => picked.has(x.outpoint)).length;
        const box = h("input", { type: "checkbox", class: "coinctl-box", checked: usable.length > 0 && on === usable.length, disabled: !usable.length, "aria-label": "Spend from " + addressTitle(g) + ", " + qbq(g.total) + " QBQ" });
        box.indeterminate = on > 0 && on < usable.length;
        box.addEventListener("change", () => { for (const x of usable) { if (box.checked) picked.add(x.outpoint); else picked.delete(x.outpoint); } render(); onChange(); });
        const open = expanded.has(g.address);
        const listId = "coinGroup" + gi;
        const toggle = h("button", { type: "button", class: "coinctl-toggle", "aria-expanded": open ? "true" : "false", "aria-controls": listId, title: open ? "Hide the coins" : "Show the coins" },
          icon("chevron"), h("span", { text: g.coins.length + (g.coins.length === 1 ? " coin" : " coins") }));
        toggle.addEventListener("click", () => { if (expanded.has(g.address)) expanded.delete(g.address); else expanded.add(g.address); render(); });
        const rows = open ? h("div", { class: "coinctl-coins", id: listId }, g.coins.map((x) => {
          const cb = h("input", { type: "checkbox", checked: picked.has(x.outpoint), disabled: !x.spendable, "aria-label": "Spend the coin of " + qbq(x.value) + " QBQ, " + describe(x) });
          cb.addEventListener("change", () => { if (cb.checked) picked.add(x.outpoint); else picked.delete(x.outpoint); render(); onChange(); });
          return h("label", { class: "coin-item" + (x.spendable ? "" : " off") }, cb, h("span", { class: "amt", text: qbq(x.value) }),
            h("span", { class: "coinctl-where" }, x.confirmed ? null : h("span", { class: "tag warn", text: "confirming" }), h("span", { text: describe(x) })),
            h("span", { class: "addr faint", text: x.outpoint }));
        })) : h("div", { id: listId, hidden: true });
        return h("div", { class: "coinctl-group" + (on ? " on" : "") },
          h("div", { class: "coinctl-head" }, box,
            h("span", { class: "coinctl-name" }, h("b", { text: addressTitle(g) }), h("span", { class: "addr", text: g.address })),
            h("span", { class: "coinctl-sum" }, h("span", { class: "amt", text: qbq(g.total) }, h("small", { text: "QBQ" })),
              g.pending ? h("small", { class: "coinctl-pending", text: qbq(g.pending) + " confirming" }) : null),
            toggle),
          rows);
      });
    });
  }
  return { root, update(list) { coins = list || []; render(); } };
}

/* The addresses of the Receive view: label (with Rename), confirmed and confirming balance,
   and whether the address was used. `rename(address, current)` opens the dialog. */
export function addressTable(c, list, rename) {
  const { h, qbq, pill, icon } = c;
  return h("div", { class: "table-wrap" }, h("table", { class: "addr-table" },
    h("thead", null, h("tr", null, h("th", { text: "#" }), h("th", { text: "Address and label" }), h("th", { class: "num", text: "Balance" }), h("th", { text: "State" }), h("th", { text: "" }))),
    h("tbody", null, [...list].reverse().map((a) => h("tr", null,
      h("td", { class: "nowrap", text: String(a.index + 1) }),
      h("td", null, h("div", { class: "addr-cell" },
        a.label ? h("b", { class: "addr-label", text: a.label }) : h("span", { class: "faint", text: "No label" }),
        h("span", { class: "addr", text: a.address }))),
      h("td", { class: "num" },
        h("span", { class: "amt" + (a.confirmed ? "" : " zero") }, qbq(a.confirmed || 0), h("small", { text: "QBQ" })),
        a.pending ? [h("br"), h("small", { class: "coinctl-pending", text: "+ " + qbq(a.pending) + " confirming" })] : null),
      h("td", null, a.used ? pill("ok", "Used") : pill("info", "Not used yet")),
      h("td", { class: "right" }, h("button", { type: "button", class: "btn btn-sm", "aria-label": "Rename address " + (a.index + 1) + (a.label ? " (" + a.label + ")" : ""), on: { click: () => rename(a.address, a.label || "") } }, icon("tag"), h("span", { text: a.label ? "Rename" : "Add label" }))))))));
}

/* The dialog that names an address. Saving an empty label removes it. */
export function renameDialog(c, address, current) {
  const { h, openModal, closeModal, button, api, toast, refreshNow } = c;
  const input = h("input", { type: "text", id: "renameIn", maxlength: "60", autocomplete: "off", value: current, placeholder: "For example: savings, invoice 12" });
  const save = async () => {
    await api("/api/receive/label", { address, label: input.value });
    closeModal();
    toast(input.value.trim() ? "Label saved." : "Label removed.");
    await refreshNow();
  };
  input.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); save().catch(c.fail); } });
  openModal({
    title: current ? "Rename address" : "Label this address",
    body: [h("span", { class: "addr", text: address }),
      h("div", { class: "field" }, h("label", { for: "renameIn", text: "Label (kept in this wallet only, never on the ledger)" }), input,
        h("div", { class: "field-hint", text: "Up to 60 characters. Leave it empty to remove the label." }))],
    actions: [button("Cancel", { on: () => closeModal() }), button("Save", { kind: "btn-primary", id: "renameSave", on: save })],
  });
  setTimeout(() => { input.focus(); input.select(); }, 30);
}
