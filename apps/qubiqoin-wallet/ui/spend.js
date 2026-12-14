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

/* Standard wallet payment, one optional change output. All arithmetic is in qubits. */
export const paymentSize = (o, inputs, change, outputs = 1) =>
  6 + inputs * o.input_bytes + (outputs + Number(change)) * o.output_bytes;

export function estimateInputs(o, coins, amount, rate, picked, outputs = 1) {
  const sizeOf = (n, change) => paymentSize(o, n, change, outputs);
  const indicative = (inputs = 1) => {
    const size = sizeOf(inputs, true);
    return { inputs, size, change: true, fee: feeFor(size, rate), enough: false, amount, extra: 0 };
  };
  if (!Number.isSafeInteger(amount) || amount <= 0) return indicative(picked?.size || 1);
  const usable = coins.filter(x => x.spendable);
  const need = n => amount + feeFor(sizeOf(n, false), rate);
  const choose = list => {
    // Mirror wallet-core: fewest inputs first, then minimize change at that count.
    list.sort((a, b) => b.value - a.value);
    let have = 0;
    const selected = new Set();
    for (const x of list) {
      selected.add(x);
      have += x.value;
      if (selected.size > o.max_inputs) return null;
      if (have >= need(selected.size)) break;
    }
    const required = need(selected.size);
    if (have < required) return null;
    const refine = target => {
      const chosen = new Set(selected);
      let sum = have;
      for (const current of [...chosen].reverse()) {
        const floor = target - sum + current.value;
        let best;
        for (let i = list.length - 1; i >= 0; i--) {
          const x = list[i];
          if (x.value >= current.value) break;
          if (x.value < floor || chosen.has(x)) continue;
          if (x.confirmed) { best = x; break; }
          if (!current.confirmed && !best) best = x;
        }
        if (best) {
          chosen.delete(current);
          chosen.add(best);
          sum += best.value - current.value;
        }
      }
      return { inputs: chosen.size, have: sum, pending: [...chosen].filter(x => !x.confirmed).length };
    };
    const first = refine(required);
    // A slightly larger input can return real change instead of losing dust.
    const size = sizeOf(selected.size, true);
    const fee = feeFor(size, rate);
    const target = amount + fee + Math.max(o.dust_floor, feeFor(o.input_bytes, rate));
    if (first.have > amount + fee && first.have < target && have >= target &&
        size <= (o.max_bytes ?? 1048576) && fee <= (o.fee_ceiling ?? Infinity)) {
      const second = refine(target);
      if (second.pending <= first.pending) return second;
    }
    return first;
  };
  let funding;
  if (picked?.size) {
    const chosen = usable.filter(x => picked.has(x.outpoint));
    if (chosen.length !== picked.size) return indicative(picked.size);
    funding = { inputs: chosen.length, have: chosen.reduce((s, x) => s + x.value, 0) };
  } else {
    funding = choose(usable.filter(x => x.confirmed)) || choose(usable);
  }
  if (!funding) return indicative();
  const { inputs, have } = funding;
  if (!Number.isSafeInteger(have) || have < need(inputs)) return indicative(inputs);
  const changeValue = have - amount - feeFor(sizeOf(inputs, true), rate);
  const change = changeValue >= Math.max(o.dust_floor, feeFor(o.input_bytes, rate));
  const size = sizeOf(inputs, change);
  const extra = change ? 0 : have - need(inputs);
  return { inputs, change, enough: true, size, fee: feeFor(size, rate) + extra, extra,
    amount, recipients: outputs, changeValue: change ? changeValue : 0 };
}

/* Block position is a local queue model. Never substitute target spacing for observations. */
export function waitWords(o, st, int, bytes, chain = {}) {
  if (o.pool_state !== "complete" || !Number.isSafeInteger(st?.blocks) || st.blocks < 1 ||
      chain.reachable === false || chain.synced === false) {
    return { head: "Timing unavailable", text: "No reliable queue estimate. Use the minimum rate.", pace: "" };
  }
  const n = st.blocks, avg = o.block_secs ?? chain.block_time_avg, count = o.block_time_window ?? chain.block_time_window;
  const measured = Number.isFinite(avg) && avg > 0 && Number.isSafeInteger(count) && count > 0;
  const pace = measured
    ? "≈ " + int(Math.max(1, Math.round(n * avg))) + " s at the recent pace · " +
      avg.toFixed(1) + " s average over " + int(count) + (count === 1 ? " interval." : " intervals.")
    : "No recent block timing sample.";
  const text = o.pool?.count === 0 ? "Your node’s queue is empty. Paying more would not help."
    : (o.pool ? int(o.pool.count) + " pending · " : "") +
      (Number.isSafeInteger(st.bytes_ahead) ? bytes(st.bytes_ahead) + " ahead at this rate." : "Queue position estimated locally.");
  return { head: n === 1 ? "Next block possible" : "Estimated queue · " + int(n) + " blocks", text, pace };
}

export function relativeFee(fee, amount) {
  if (!Number.isSafeInteger(fee) || !Number.isSafeInteger(amount) || fee <= 0 || amount <= 0) return "";
  const percent = 100 * fee / amount;
  if (percent < 0.00001) return "<0.00001%";
  return Number(percent.toFixed(5)) + "%";
}

/* Do not silently replace a selected rate with a more expensive one.
   On a capacity change the user must explicitly choose a new tier. */
export function retainRate(rates, selected) {
  if (!rates.length) return { rate: selected, confirm: false };
  if (!selected || rates.includes(selected)) return { rate: selected || rates[0], confirm: false };
  return { rate: rates[0], confirm: rates[0] > selected };
}

export function tierName(e) {
  if (e?.rate === 1) return "Economy";
  if (e?.rate === 10) return "Standard";
  if (e?.tier === "priority") return "Priority";
  return e?.adaptive ? "Compatible" : "Minimum";
}

export function feeControl(c, prefix, model, onEstimate = () => {}) {
  const { h, int, bytes, qbq, setText, api, state } = c;
  let opts, selected = 0, pendingChoice = false, generation = 0, requested = 0, timer, loading = false, stamp = 0, key, choices = [];
  const id = name => prefix + name;
  const money = n => qbq(n) + " QBQ";
  const out = h("strong", { class: "feectl-fee", id: id("Out"), text: "—" });
  const total = h("div", { class: "feectl-totals" });
  const share = h("div", { class: "feectl-share" });
  const note = h("div", { class: "field-hint", id: id("Note") });
  const eta = h("b", { id: id("EtaHead") });
  const pace = h("div", { class: "field-hint" });
  const detail = h("div", { id: id("RateText"), class: "field-hint" });
  const rateField = h("input", { type: "hidden", readOnly: true, id: id("Rate") });
  const charge = h("div", { class: "feectl-extra" });
  const coverage = h("div", { class: "field-hint feectl-coverage" });
  const label = h("span", { class: "t-label", text: "Estimated network fee" });
  const select = rate => {
    if (choices.some(x => x.rate === rate)) { pendingChoice = false; selected = rate; recompute(); }
  };
  const mode = (suffix, text, onClick) => h("button", { type: "button", class: "btn btn-sm", id: id(suffix),
    disabled: true, on: { click: onClick } }, h("span", { text }), h("small"));
  const economy = mode("Economy", "Economy", () => select(opts.rates.economy));
  const standard = mode("Standard", "Standard", () => select(opts.adaptive ? opts.rates.standard : opts.min_relay));
  const compatible = mode("Compatible", "Compatible", () => select(opts.rates.compatible));
  const priority = mode("Express", "Priority", () => select(opts.rates.express));
  const range = h("input", { type: "range", class: "feectl-range", min: 0, max: 0, step: 1,
    id: id("Range"), disabled: true, "aria-label": "Fee by estimated block position",
    on: { input: () => select(choices[Number(range.value)]?.rate) } });
  const step = (suffix, text, delta) => h("button", { class: "feectl-step", type: "button", id: id(suffix),
    text, "aria-label": delta < 0 ? "Lower fee" : "Higher fee", on: { click: () => select(choices[Number(range.value) + delta]?.rate) } });
  const down = step("Down", "−", -1), up = step("Up", "+", 1);
  const row = h("div", { class: "feectl-row", hidden: true }, down, range, up);
  const root = h("div", { class: "feectl" },
    h("div", { class: "feectl-head", "aria-live": "polite" }, label, out), total, share,
    h("div", { class: "fee-choice" }, h("div", { class: "cluster" }, economy, standard, compatible, priority), row),
    charge, h("div", { class: "feectl-eta" }, eta), note, pace, coverage,
    h("details", { class: "feectl-details" }, h("summary", { text: "How this fee is calculated" }), detail, rateField));
  const chainKey = () => [state()?.chain?.height, state()?.chain?.mempool_count].join("/");
  function clear(message) {
    choices = [];
    opts = null;
    economy.disabled = standard.disabled = compatible.disabled = priority.disabled = range.disabled = row.hidden = true;
    rateField.value = "";
    for (const x of [detail, pace, eta, total, share, charge, coverage]) setText(x, "");
    setText(out, "—");
    setText(note, message);
  }
  function reset() {
    clearTimeout(timer);
    generation++;
    loading = false;
    stamp = requested = selected = 0;
    pendingChoice = false;
    clear("Checking the network fee…");
  }
  function recompute() {
    if (!opts || opts.wallet !== state()?.active) return;
    const o = opts;
    const base = model(o, o.min_relay);
    const current = model(o, selected || o.min_relay);
    const size = current.size;
    const validSize = o.estimate_size === size;
    const limited = validSize && o.ceiling_limited;
    const discount = o.adaptive && o.min_relay < 1000;
    choices = limited || !validSize ? [] : o.steps.filter(step => {
      const quote = model(o, step.rate);
      if (quote.fee > o.fee_ceiling) return false;
      if (step.rate === o.min_relay) return true;
      if (o.adaptive && (step.rate === 10 || step.rate === 1000)) {
        return (!base.enough || quote.enough) && !quote.extra;
      }
      return base.enough && !base.extra && o.pool_state === "complete" &&
        step.rate <= o.min_relay * 2 && state()?.chain?.synced && state()?.chain?.reachable !== false &&
        quote.enough && !quote.extra && quote.size === size && quote.fee === step.fee;
    });
    const pick = retainRate(choices.map(x => x.rate), selected);
    if (pick.confirm) pendingChoice = true;
    selected = pick.rate || selected;
    const rate = selected || o.min_relay;
    const est = model(o, rate);
    const i = Math.max(0, choices.findIndex(x => x.rate === rate));
    const fast = choices.find(x => x.rate === o.rates.express);
    const words = waitWords(o, est.extra ? null : choices[i], int, bytes, state()?.chain);
    const capped = limited || est.fee > o.fee_ceiling;
    const canEstimate = validSize && est.size === size && choices.length && !pendingChoice;
    onEstimate(o, est, rate);
    function showMode(btn, label, value, visible) {
      const available = choices.some(x => x.rate === value);
      btn.hidden = !visible;
      btn.disabled = !available;
      btn.setAttribute("aria-pressed", String(available && !pendingChoice && value === rate));
      setText(btn.firstElementChild, label);
      const quote = available ? model(o, value) : null;
      setText(btn.lastElementChild, quote ? int(quote.fee) + (quote.fee === 1 ? " qubit" : " qubits") : "Unavailable");
    }
    showMode(economy, "Economy", o.rates.economy, o.adaptive);
    showMode(standard, o.adaptive ? "Standard" : "Minimum", o.adaptive ? o.rates.standard : o.min_relay, true);
    showMode(compatible, "Compatible", o.rates.compatible, o.adaptive);
    showMode(priority, "Priority", fast?.rate, !o.adaptive || !!fast);
    priority.title = fast ? "+" + money(fast.fee - base.fee) + " for an earlier estimated block" : "No better block position available";
    range.max = String(Math.max(0, choices.length - 1));
    range.value = String(i);
    range.setAttribute("aria-valuetext", money(est.fee) + " · " + words.head);
    range.style.setProperty("--pct", (i * 100 / Math.max(1, choices.length - 1)) + "%");
    down.disabled = !i;
    up.disabled = i >= choices.length - 1;
    range.disabled = row.hidden = !fast || discount || choices.length <= 1;
    rateField.value = canEstimate ? rate : "";
    setText(label, pendingChoice ? "Choose a new fee" : est.enough ? "Estimated network fee" : "Example network fee");
    setText(out, pendingChoice ? "—" : money(est.fee));
    setText(total, est.enough && !pendingChoice ? "Total including fee  " + money(est.amount + est.fee) +
      (est.changeValue ? "   ·   Change to you  " + money(est.changeValue) : "") : "");
    const count = est.recipients || 1;
    const high = est.enough && est.fee * 100 >= est.amount;
    share.classList.toggle("high", high);
    setText(share, !est.enough || pendingChoice ? "" : "Fee ≈ " + relativeFee(est.fee, est.amount) +
      (count > 1 ? " of the batch · one fee for " + int(count) + " recipients" :
        " of the payment" + (high ? " · Check the total before signing." : "")));
    const forecast = choices[i];
    const premium = forecast?.tier === "priority";
    const added = (i && est.fee > base.fee) ? "+" + money(est.fee - base.fee) + " over minimum" : "";
    setText(charge, pendingChoice ? "Your previous rate is unavailable. Select a fee to continue." :
      est.extra ? "Includes " + money(est.extra) + " too small to return as change." :
      premium && choices[0]?.blocks && forecast.blocks ? added + " · " + choices[0].blocks + " → " + forecast.blocks + " blocks" :
      added || (fast ? "Priority would add " + money(fast.fee - base.fee) + "." : ""));
    setText(eta, capped ? "Fee above your limit" : !validSize ? "Checking queue…" : canEstimate ? words.head : "");
    const pressure = o.adaptive && o.min_relay > 1 ? (o.min_relay === 10 ?
      "The queue is full for Economy. " : "The queue is full for low fees. ") : "";
    setText(note, capped ? "Your fee limit blocks this payment." : !validSize ? "" :
      pressure + (est.extra ? "The remainder changes the effective rate. Check the exact fee in review." : pendingChoice ? "" : words.text));
    setText(coverage, !o.adaptive ? "" : rate < 1000 ?
      "Low fees need upgraded nodes and miners. Confirmation may take longer during rollout." :
      "Compatible uses the original relay rate accepted by older nodes.");
    setText(pace, canEstimate && words.pace ? words.pace + " Timing varies." : "");
    setText(detail, int(est.size) + " bytes × " + int(rate) + (rate === 1 ? " qubit" : " qubits") +
      " per 1,000 bytes, rounded up. Funding inputs: " + int(est.inputs) +
      ". The review shows the exact charge. Queue checked at " + new Date(stamp).toLocaleTimeString("en-US") + ".");
    if (o.estimate_size === est.size && !loading) { clearTimeout(timer); requested = est.size; }
    if (o.estimate_size !== est.size && requested !== est.size && !loading) {
      clearTimeout(timer);
      requested = est.size;
      timer = setTimeout(() => load(est.size), 180);
    }
  }
  async function load(size) {
    clearTimeout(timer);
    const owner = state()?.active;
    if (!owner || !state()?.unlocked) return;
    const mine = ++generation;
    key = chainKey();
    requested = size ?? (opts ? model(opts, selected || opts.min_relay).size : prefix === "split" ? 37285 : 0);
    loading = true;
    try {
      const data = await api("/api/send/options?rate=" + selected + "&size=" + requested);
      if (mine !== generation || state()?.active !== owner || !state()?.unlocked || data.wallet !== owner) return;
      stamp = Date.now();
      opts = data;
      loading = false;
      recompute();
    } catch (e) {
      if (mine === generation) { stamp = Date.now(); clear(e.message); }
    } finally {
      if (mine === generation) loading = false;
    }
  }
  function tick() {
    if (document.hidden || loading) return;
    if (Date.now() - stamp > 15000 || chainKey() !== key) load();
    else recompute();
  }
  function quote() {
    recompute();
    if (pendingChoice) throw new Error("Choose a new fee before reviewing.");
    if (!opts || !choices.some(x => x.rate === selected) || opts.wallet !== state()?.active ||
        model(opts, selected).size !== opts.estimate_size || Date.now() - stamp > 30000) {
      load();
      throw new Error("Check the current network fee and your fee limit before reviewing.");
    }
    return { wallet: opts.wallet, fee_rate: selected, express: selected === opts.rates.express };
  }
  return { root, recompute, reset, load, tick, quote, options: () => opts };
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
    h("summary", null, icon("chevron"), "Choose funding inputs (advanced)"),
    h("div", { class: "stack" },
      h("p", { class: "muted", text: "Your balance is a set of separate coins (the UTXO model, as in Bitcoin). The wallet normally picks them itself: as few as possible, which keeps the fee low and does not link more of your addresses on the public ledger than needed." }),
      h("div", { class: "cluster" }, summary, clear),
      list,
      h("p", { class: "faint", text: "Change always goes to a fresh change address of this wallet. Each input adds about 37 kB and one signature." })));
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
      ? "Spends exactly " + chosen.length + (chosen.length === 1 ? " input" : " inputs") + " from " + addrs.size + (addrs.size === 1 ? " address" : " addresses") + ": " + qbq(chosen.reduce((s, x) => s + x.value, 0)) + " QBQ."
      : "Automatic: the wallet chooses.");
    clear.hidden = !chosen.length;
    put(list, [coins, [...picked].sort(), [...expanded].sort()], () => {
      if (!coins.length) return [h("p", { class: "faint", text: "No spendable inputs." })];
      return groups().map((g, gi) => {
        const usable = g.coins.filter((x) => x.spendable);
        const on = usable.filter((x) => picked.has(x.outpoint)).length;
        const box = h("input", { type: "checkbox", class: "coinctl-box", checked: usable.length > 0 && on === usable.length, disabled: !usable.length, "aria-label": "Spend from " + addressTitle(g) + ", " + qbq(g.total) + " QBQ" });
        box.indeterminate = on > 0 && on < usable.length;
        box.addEventListener("change", () => { for (const x of usable) { if (box.checked) picked.add(x.outpoint); else picked.delete(x.outpoint); } render(); onChange(); });
        const open = expanded.has(g.address);
        const listId = "coinGroup" + gi;
        const toggle = h("button", { type: "button", class: "coinctl-toggle", "aria-expanded": open ? "true" : "false", "aria-controls": listId, title: open ? "Hide the coins" : "Show the coins" },
          icon("chevron"), h("span", { text: g.coins.length + (g.coins.length === 1 ? " input" : " inputs") }));
        toggle.addEventListener("click", () => { if (expanded.has(g.address)) expanded.delete(g.address); else expanded.add(g.address); render(); });
        const rows = open ? h("div", { class: "coinctl-coins", id: listId }, g.coins.map((x) => {
          const cb = h("input", { type: "checkbox", checked: picked.has(x.outpoint), disabled: !x.spendable, "aria-label": "Spend the input of " + qbq(x.value) + " QBQ, " + describe(x) });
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
