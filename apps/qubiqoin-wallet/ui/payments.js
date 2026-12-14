/* The desktop sees two independent streams. Only outputs retained by the
   wallet AND present in confirmed history can settle an invoice. */
const tab = (id, label, icon, sub) => ({ id, label, title: label, icon, sub });
export const paymentTabs = [
  { group: "Payments" },
  tab("qpay", "Q-Pay", "qpay", "Request QBQ with a fresh address and a QR code for each invoice."),
  tab("qverify", "Q-Verify", "qverify", "Check a payment against the active wallet’s records."),
  tab("qalert", "Q-Alert", "qalert", "Follow incoming payments and network changes while this wallet is unlocked."),
];

export function invoiceUri(inv) {
  const digits = String(inv.amount).padStart(9, "0");
  const fraction = digits.slice(-8).replace(/0+$/, "");
  const amount = digits.slice(0, -8) + (fraction ? "." + fraction : "");
  return "qubiqoin:" + inv.address + "?amount=" + amount + "&id=" + inv.id + "&expires=" + inv.expires
    + (inv.label ? "&label=" + encodeURIComponent(inv.label) : "");
}

// Decoding a request never authorizes a payment. The wallet still checks
// the address checksum, amount, fee and network before building a plan.
export function paymentRequest(text, prefix, now = Math.floor(Date.now() / 1000)) {
  if (!/^qubiqoin:/i.test(text)) return null;
  const invalid = new Error("This Q-Pay request is incomplete or malformed.");
  const match = /^qubiqoin:([dt]?qbq1q[023456789acdefghjklmnpqrstuvwxyz]{58})\?([^?#]+)$/.exec(text);
  if (!match || text.length > 600 || /[^\x21-\x7e]/.test(text)) throw invalid;
  const [, address, query] = match;
  if (!address.startsWith(prefix + "1")) throw new Error("This Q-Pay request is for a different network.");
  const fields = new Map();
  for (const pair of query.split("&")) {
    const parts = /^(amount|id|expires|label)=([^=]*)$/.exec(pair);
    if (!parts || fields.has(parts[1])) throw invalid;
    fields.set(parts[1], parts[2]);
  }
  const amount = fields.get("amount") || "", id = fields.get("id") || "";
  const deadline = fields.get("expires") || "";
  if (!/^(0|[1-9][0-9]{0,7})(?:\.[0-9]{1,8})?$/.test(amount) ||
      !/^[0-9a-f]{32}$/.test(id) || !/^[1-9][0-9]{0,9}$/.test(deadline)) throw invalid;
  const [whole, frac = ""] = amount.split(".");
  const qubits = Number(whole + frac.padEnd(8, "0"));
  if (!qubits || qubits > 21_000_000 * 100_000_000) throw invalid;
  let label;
  try { label = decodeURIComponent((fields.get("label") || "").replace(/\+/g, " ")); }
  catch { throw invalid; }
  if (label.length > 40 || /[\x00-\x1f\x7f-\x9f\u2028-\u202e\u2066-\u2069]/.test(label)) throw invalid;
  const expires = Number(deadline);
  if (expires <= now) throw new Error("This Q-Pay request has expired. Ask for a fresh invoice.");
  return { address, id, amount, qubits, expires, label };
}

// An expired invoice can still be looked up. Never take the requested amount,
// address or deadline from a pasted code as proof of the original terms.
export function verificationId(text, invoices, prefix) {
  const req = paymentRequest(text, prefix, 0);
  if (!req) return text.toLowerCase();
  const stored = invoices.find(inv => inv.id === req.id);
  if (!stored || stored.address !== req.address || stored.amount !== req.qubits ||
      stored.label !== req.label || stored.expires !== req.expires)
    throw new Error("The request does not match an invoice in this wallet.");
  return req.id;
}

export function paymentIndex(wallet, pool) {
  const history = new Map(wallet.history.map(row => [row.id, row]));
  const addresses = new Set(wallet.receive.addresses.map(a => a.address));
  const seen = new Set(), byAddress = new Map(), byTx = new Map();
  function add(o, confirmed) {
    const row = history.get(o.id);
    if (confirmed) {
      if (row?.state !== "confirmed" || row.direction !== "in" || row.kind === "mined" ||
          !Number.isSafeInteger(row.confirmations) || row.confirmations < 1) return;
    } else if (row && !(row.state === "reorged" && row.kind === "received" && row.direction === "in")) {
      // Ignore own broadcasts and races with the next block. A payment
      // removed by a reorganization can reappear in the current pool.
      return;
    }
    if (!addresses.has(o.address) || !/^[0-9a-f]{64}$/.test(o.id) ||
        !Number.isSafeInteger(o.index) || o.index < 0 || !Number.isSafeInteger(o.value) || o.value <= 0) return;
    const key = o.id + ":" + o.index;
    if (seen.has(key)) return;
    seen.add(key);
    const output = { ...o, key, confirmations: confirmed ? row.confirmations : 0, time: confirmed ? row.time || 0 : 0 };
    if (!byAddress.has(o.address)) byAddress.set(o.address, []);
    byAddress.get(o.address).push(output);
    if (!byTx.has(o.id)) byTx.set(o.id, []);
    byTx.get(o.id).push(output);
  }
  for (const output of wallet.payments?.outputs || []) add(output, true);
  for (const output of pool) add(output, false);
  return { history, byAddress, byTx };
}

// One temporary history row per transaction, even if several outputs paid
// different addresses of this wallet. Only live matches enter the total.
export function incomingActivity(index, previous = [], coverage = "complete") {
  const rows = [], seen = new Set();
  let total = 0;
  for (const [id, outputs] of index.byTx) {
    const amount = outputs.reduce((sum, o) => sum + (o.confirmations ? 0 : o.value), 0);
    if (!amount) continue;
    if (!Number.isSafeInteger(amount + total) || amount + total > 2_100_000_000_000_000) {
      coverage = "partial";
      continue;
    }
    total += amount;
    seen.add(id);
    rows.push({ id, amount, observed: true, direction: "in", kind: "received", state: "pending", confirmations: 0,
      note: "The node reports this payment in its mempool. It can disappear before confirmation." });
  }
  const count = rows.length;
  // Losing sight of a transaction does not confirm it or prove a drop.
  // Keep a bounded session-only record until verified history takes over.
  for (const prior of previous) {
    if (seen.has(prior.id) || index.history.has(prior.id)) continue;
    const absent = coverage === "complete" || prior.state === "absent";
    rows.push({ ...prior, state: absent ? "absent" : "unknown",
      note: absent ? "No longer in the node’s mempool. It may have been dropped, replaced or included in a block awaiting verification."
        : "Previously seen in the mempool. Its current status is unavailable." });
    if (rows.length >= count + 50) break;
  }
  return { count, total, rows, coverage };
}

export function paymentHistory(history, incoming) {
  if (!incoming.length) return history;
  const ids = new Set(incoming.map(r => r.id));
  return [...incoming, ...history.filter(r => !ids.has(r.id))];
}

export function invoiceStatus(inv, index, now) {
  const outputs = index.byAddress.get(inv.address) || [];
  let confirmed = 0, pending = 0, onTime = 0;
  for (const o of outputs) {
    if (o.confirmations) {
      confirmed += o.value;
      if (o.time && o.time < inv.expires) onTime += o.value;
    } else pending += o.value;
  }
  const expired = now >= inv.expires;
  const paid = confirmed >= inv.amount;
  const late = paid && onTime < inv.amount;
  const over = confirmed > inv.amount;
  const state = late ? "Paid late" : over ? "Overpaid" : paid ? "Paid" :
    expired ? "Expired" : pending ? "Pending" : confirmed ? "Partially paid" : "Awaiting payment";
  const tone = late || over ? "warn" : paid ? "ok" : expired || pending || confirmed ? "warn" : "info";
  return { confirmed, pending, expired, paid, late, state, tone, outputs };
}

export function buildPayments(c, view, card) {
  const { h, api, field, button, notice, put, qbq, pill, when, hashbox } = c;
  const now = () => Math.floor(Date.now() / 1000);
  const amount = value => qbq(value) + " QBQ";
  const short = id => id.slice(0, 9) + "…" + id.slice(-6);
  const text = value => h("p", { class: "muted", text: value });
  const row = (key, value) => h("div", { class: "row" }, h("span", { text: key }), h("b", { text: value }));
  const list = id => h("div", { class: "pay-list", id });
  const details = id => h("div", { class: "pay-details stack", id });
  const item = (title, sub, ...actions) => h("div", { class: "pay-item" },
    h("div", null, h("b", { text: title }), h("small", { text: sub })), h("div", { class: "cluster" }, actions));
  const heading = inv => inv.label || "Invoice " + short(inv.id);
  const switchTo = id => {
    lookup.value = query = id;
    compare.value = against = "";
    c.go("qverify");
  };
  const statusLine = () => h("p", { class: "faint", text: poolNote });
  let owner, generation = 0, selected = "", query = "", against = "", previous = null;
  let pool = [], events = [], invoices = [], index, poolNote = "", nextPoll = 0, checking = false;
  let live = false, wakeTimer = 0, nextWake = 0;
  let incoming = [], coverage = "checking", connection = "", lastScan = 0, scanId = 0;

  // Q-Pay
  const requested = h("input", { id: "qpayAmount", inputmode: "decimal", maxlength: 24, autocomplete: "off", placeholder: "0.00" });
  const label = h("input", { id: "qpayLabel", maxlength: 40, autocomplete: "off", placeholder: "Order number or description" });
  const lifetime = h("select", { id: "qpayLifetime" },
    [[900, "15 minutes"], [3600, "1 hour"], [86400, "1 day"], [604800, "7 days"]].map(([value, title]) => h("option", { value }, title)));
  lifetime.value = "3600";
  const invoiceList = list("qpayList"), preview = details("qpayPreview"), summary = details("qpaySummary");
  const create = button("Create invoice", { id: "qpayCreate", kind: "btn-primary", icon: "plus", on: async () => {
    const current = generation;
    const inv = await api("/api/payments/invoice", {
      wallet: c.state().active, amount: requested.value.trim(), label: label.value.trim(), lifetime: Number(lifetime.value),
    });
    if (current !== generation) return;
    selected = inv.id;
    requested.value = label.value = "";
    await c.refreshNow();
    showRequest();
  } });
  const qpay = view("qpay",
    h("div", { class: "pay-grid" },
      c.paired ? card("Q-Pay", "lock", text("Open the desktop wallet to create an invoice.")) :
        card("New invoice", "plus",
          field("Amount in QBQ", requested), field("Label (optional)", label, "Visible to anyone who scans the code."),
          field("Expires in", lifetime), create,
          text("Each invoice uses a new receiving address. The request is saved in this wallet.")),
      card("Payment request", "qpay", preview, summary)),
    card("Invoices", "history", invoiceList));

  function showRequest() {
    if (!qpay.root.hidden && matchMedia("(max-width: 1020px)").matches)
      preview.closest(".card").scrollIntoView({ block: "start" });
  }

  function renderRequest(inv) {
    if (!inv) return [h("div", { class: "pay-empty" }, c.icon("receive"), h("b", { text: "No invoice selected" }),
      text("Create an invoice to show a QR code and track payment here."))];
    const uri = invoiceUri(inv);
    const qr = h("div", { class: "qr-box", id: "qpayQr" }, text("Preparing QR code…"));
    const save = button("Save QR", { icon: "download", disabled: true });
    async function draw() {
      try {
        const matrix = await api("/api/qr?d=" + encodeURIComponent(uri));
        if (!qr.isConnected) return;
        const svg = c.drawQr(matrix);
        svg.setAttribute("aria-label", "Q-Pay request for " + amount(inv.amount));
        svg.setAttribute("viewBox", "-4 -4 " + (matrix.size + 8) + " " + (matrix.size + 8));
        qr.replaceChildren(svg);
        save.disabled = false;
        save.onclick = () => {
          if (now() >= inv.expires) return c.toast("This invoice has expired.", true);
          const canvas = h("canvas", { width: (matrix.size + 8) * 8, height: (matrix.size + 8) * 8 });
          const ctx = canvas.getContext("2d");
          ctx.fillStyle = "#fff";
          ctx.fillRect(0, 0, canvas.width, canvas.height);
          ctx.fillStyle = "#000";
          matrix.rows.forEach((row, y) => [...row].forEach((bit, x) => {
            if (bit === "1") ctx.fillRect((x + 4) * 8, (y + 4) * 8, 8, 8);
          }));
          canvas.toBlob(blob => {
            if (!save.isConnected || !blob) return;
            const href = URL.createObjectURL(blob);
            h("a", { href, download: "Q-Pay-" + inv.id + ".png" }).click();
            setTimeout(() => URL.revokeObjectURL(href), 30000);
          }, "image/png");
        };
      } catch {
        qr.replaceChildren(button("Retry QR code", { on: draw }));
      }
    }
    draw();
    const copy = button("Copy payment request", { icon: "copy", on: b => {
      if (now() >= inv.expires) throw new Error("This invoice has expired.");
      return c.copyChecked(uri, b);
    } });
    return [h("div", { class: "pay-code" }, qr, h("div", { class: "stack" },
      h("strong", { text: amount(inv.amount) }), h("b", { text: heading(inv) }),
      h("div", { class: "cluster" }, copy, save)))];
  }

  function amounts(inv, result) {
    return h("div", { class: "rows" },
      row("Requested", amount(inv.amount)), row("Confirmed", amount(result.confirmed)),
      row("Pending", amount(result.pending)), row("Expires", when(inv.expires)));
  }
  function paymentWarning(inv, r) {
    if (r.late) return notice("warn", "Check the payment time", "The block time places the full payment after the invoice deadline.");
    if (r.confirmed > inv.amount) return notice("warn", "Overpayment", amount(r.confirmed - inv.amount) + " above the request.");
    if (r.pending) return notice("warn", "Waiting for a block", "A pending transaction can disappear. Wait for the wallet to confirm the payment.");
    if (r.expired && !r.paid) return notice("warn", "Invoice expired", "The address can still receive funds. Review any late payment here.");
    if (r.confirmed && !r.paid) return notice("warn", "Payment incomplete", amount(inv.amount - r.confirmed) + " remains due.");
    return null;
  }
  function showInvoices() {
    const rows = invoices.map(inv => ({ inv, r: invoiceStatus(inv, index, now()) }));
    const current = rows.find(x => x.inv.id === selected) || rows[0];
    const { inv, r } = current || {};
    const open = inv && !r.expired && !r.outputs.length;
    put(preview, [inv, open], () => !inv || open ? renderRequest(inv) : [h("h2", { text: heading(inv) })]);
    put(summary, [current, poolNote], () => !inv ? [] : [
      h("div", { class: "card-head" }, pill(r.tone, r.state),
        button("Q-Verify", { icon: "qverify", small: true, on: () => switchTo(inv.id) })),
      amounts(inv, r), paymentWarning(inv, r), statusLine(),
      h("details", null, h("summary", { text: "Invoice ID and address" }),
        hashbox(inv.id, "Copy ID"), hashbox(inv.address, "Copy address")),
    ]);
    put(invoiceList, rows.map(({ inv, r }) => [inv, r.state, r.tone]), data => data.length ?
      data.map(([entry, state, tone]) => item(heading(entry), amount(entry.amount) + " · " + when(entry.created),
        pill(tone, state),
        button("Show", { small: true, on: () => { selected = entry.id; c.go("qpay"); showRequest(); } }),
        button("Verify", { small: true, on: () => switchTo(entry.id) }))) :
      [text("No invoices in this wallet yet.")]);
  }

  // Q-Verify
  const lookup = h("input", { id: "qverifyId", autocomplete: "off", spellcheck: "false", maxlength: 601, placeholder: "Paste a Q-Pay request or full ID" });
  const compare = h("select", { id: "qverifyInvoice" });
  const results = details("qverifyResult");
  results.setAttribute("aria-live", "polite");
  function verify() {
    query = lookup.value.trim();
    against = compare.value;
    showVerification();
  }
  lookup.addEventListener("keydown", e => { if (e.key === "Enter") verify(); });
  lookup.addEventListener("input", () => { query = ""; showVerification(); });
  compare.addEventListener("change", verify);
  const qverify = view("qverify", h("div", { class: "pay-grid" },
    card("Look up a payment", "qverify", field("Q-Pay request, invoice ID or transaction ID", lookup),
      field("Compare with an invoice", compare, "Choose an invoice alone or add a transaction ID to check a specific payment."),
      button("Verify", { id: "qverifyCheck", icon: "check", kind: "btn-primary", on: verify }),
      text("Only this wallet’s verified history counts toward the confirmed total. A QR code alone cannot prove payment.")),
    card("Result", "check", results)));

  function payments(outputs) {
    return outputs.map(o => h("div", { class: "stack-sm" },
      row(amount(o.value), o.confirmations ? c.int(o.confirmations) + " confirmation" + (o.confirmations === 1 ? "" : "s") : "Pending"),
      hashbox(o.id, "Copy txid")));
  }
  function showVerification() {
    put(compare, invoices, data => [h("option", { value: "" }, "No comparison"),
      ...data.map(inv => h("option", { value: inv.id }, heading(inv) + " · " + amount(inv.amount) + " · " + short(inv.id)))]);
    compare.value = against;
    if (lookup.value.trim() && !query) {
      put(results, "editing", () => [text("Choose Verify to check this ID.")]);
      return;
    }
    let id;
    try { id = verificationId(query || against, invoices, c.state().app.address_prefix); }
    catch (e) {
      put(results, e.message, () => [notice("warn", "Unrecognized request", e.message)]);
      return;
    }
    const inv = invoices.find(x => x.id === (against || id));
    const r = inv && invoiceStatus(inv, index, now());
    const tx = incoming.find(row => row.id === id) || index.history.get(id), outputs = index.byTx.get(id) || [];
    put(results, [id, against, inv, r, tx, outputs, poolNote], () => {
      if (!id) return [text("Select an invoice or enter a full ID to check its status.")];
      if (!/^(?:[a-f0-9]{32}|[a-f0-9]{64})$/.test(id))
        return [notice("warn", "Check the ID", "Use a 32-character invoice ID or a 64-character transaction ID.")];
      if (id.length === 32 && (!inv || inv.id !== id))
        return [notice("warn", "No matching invoice", "Check the ID, selected invoice and active wallet.")];
      if (id.length === 64 && !tx && !outputs.length)
        return [notice("warn", "Transaction not found", "This wallet has no record of that transaction."), statusLine()];
      if (inv) {
        const matching = r.outputs.filter(o => o.id === id);
        const check = id.length === 64;
        if (check && !matching.length) return [notice("warn", "No matching payment", "This transaction has no incoming payment to the selected invoice address."), hashbox(id, "Copy txid")];
        return [
          check && notice("info", matching[0].confirmations ? "Confirmed payment to this address" : "Pending payment to this address",
            "This transaction accounts for " + amount(matching.reduce((sum, o) => sum + o.value, 0)) + ". Totals below include all payments."),
          h("div", { class: "card-head" }, h("b", { text: heading(inv) }), pill(r.tone, r.state)),
          hashbox(inv.id, "Copy ID"), hashbox(inv.address, "Copy address"), amounts(inv, r),
          paymentWarning(inv, r), statusLine(), payments(check ? matching : r.outputs),
        ];
      }
      const confirmed = tx?.state === "confirmed" && tx.confirmations > 0;
      const title = tx?.kind === "mined" ? "Mining payout" : tx?.direction === "out" ? "Outgoing transaction" : "Incoming transaction";
      return [
        h("div", { class: "card-head" }, h("b", { text: title }), pill(confirmed ? "ok" : "warn",
          tx?.state === "absent" ? "No longer seen" : tx?.state === "unknown" ? "Status unavailable" : tx?.state === "pending" ? "Pending" : tx?.state || "Pending")),
        hashbox(id, "Copy txid"), tx ? text(tx.note) : notice("warn", "Pending", "The node reports this transaction. It has no confirmations."),
        tx && row(tx.observed ? "Observed amount" : "Wallet amount", amount(tx.amount)), tx && row("Confirmations", c.int(tx.confirmations)),
        outputs.map(o => h("div", { class: "stack-sm" }, row("Output " + o.index, amount(o.value)), hashbox(o.address, "Copy address"))),
        statusLine(),
      ];
    });
  }

  // Q-Alert. Keep the event log in memory only, scoped to one unlock.
  const toggles = ["Incoming payments", "New receiving addresses", "Network status changes"].map((title, i) =>
    h("input", { id: "qalert" + i, type: "checkbox", checked: true, "aria-label": title }));
  const watch = h("select", { id: "qalertAddress" });
  const activity = list("qalertHistory"), monitoring = details("qalertStatus");
  const qalert = view("qalert", h("div", { class: "pay-grid" },
    card("In-app notifications", "qalert",
      toggles.map(box => h("label", { class: "pay-check" }, box, box.getAttribute("aria-label"))),
      field("Payments to", watch), text("Notifications run in this window. Locking or switching wallets clears this session.")),
    card("Monitoring", "dna", monitoring)),
    card("This session", "history", activity));

  function showAlerts(s) {
    const chosen = watch.value;
    put(watch, s.wallet.receive.addresses.map(a => [a.address, a.label]), data =>
      [h("option", { value: "" }, "All receiving addresses"),
        ...data.map(([address, name]) => h("option", { value: address }, (name ? name + " · " : "") + short(address)))]);
    watch.value = chosen;
    if (watch.selectedIndex < 0) watch.value = "";
    put(monitoring, [s.chain.stage, s.chain.height, s.chain.peers, poolNote, s.sync_error], () => [
      pill(s.chain.stage === "ready" && !s.sync_error && s.chain.peers !== 0 ? "ok" : "warn",
        s.sync_error ? "Sync error" : s.chain.stage === "ready" && s.chain.peers === 0 ? "No peers connected" : s.chain.stage_text),
      h("div", { class: "rows" }, row("Verified block", c.int(s.chain.height)), row("Peers", c.int(s.chain.peers))),
      statusLine(), button("Open DNA", { icon: "dna", on: () => c.go("dna") }),
    ]);
    put(activity, events, data => data.length ? data.map(e => item(e.title, when(e.at) + (e.sub ? " · " + e.sub : ""),
      e.id && button("Verify", { small: true, on: () => switchTo(e.id) }))) : [text("New alerts will appear here.")]);
  }

  function observe(s) {
    const addresses = new Set(s.wallet.receive.addresses.map(a => a.address));
    const network = s.sync_error ? "sync error" : s.chain.stage === "ready" && s.chain.peers === 0 ? "no peers" : s.chain.stage;
    const seen = new Map(), fresh = [];
    const add = (title, sub = "", id, pendingKey) => fresh.push({ title, sub, id, pendingKey, at: now() });
    for (const [address, entries] of index.byAddress) {
      for (const o of entries) {
        const key = address + o.id;
        if (seen.has(key)) continue;
        const confirmed = !!o.confirmations;
        seen.set(key, { confirmed, id: o.id, address });
        if (!previous || previous.seen.get(key)?.confirmed === confirmed || !toggles[0].checked ||
            (watch.value && watch.value !== address)) continue;
        if (!confirmed && events.some(e => e.pendingKey === key)) continue;
        const value = index.byTx.get(o.id).filter(x => x.address === address).reduce((sum, x) => sum + x.value, 0);
        add(confirmed ? "Payment confirmed" : "Incoming payment pending", amount(value) + " · " + short(address),
          o.id, confirmed ? undefined : key);
      }
    }
    if (previous) {
      for (const [key, o] of previous.seen) {
        if (o.confirmed && !seen.get(key)?.confirmed && toggles[0].checked && (!watch.value || watch.value === o.address))
          add("Payment lost confirmation", short(o.address), o.id);
      }
      if (toggles[1].checked) {
        for (const a of addresses) if (!previous.addresses.has(a)) add("New receiving address", short(a));
      }
      if (toggles[2].checked && network !== previous.network) add("Network change", network);
    }
    previous = { seen, addresses, network };
    if (fresh.length) {
      events = fresh.reverse().concat(events).slice(0, 50);
      c.toast("Q-Alert · " + (fresh.length === 1 ? fresh[0].title : fresh.length + " new notifications"));
      c.tone("nav");
    }
  }

  function render(s) {
    invoices = s.wallet.payments?.invoices || [];
    index = paymentIndex(s.wallet, pool);
    const snapshot = incomingActivity(index, incoming, coverage);
    incoming = snapshot.rows;
    c.onIncoming({ ...snapshot, live, wallet: owner, open: switchTo });
    observe(s);
    if (!qpay.root.hidden) showInvoices();
    if (!qverify.root.hidden) showVerification();
    if (!qalert.root.hidden) showAlerts(s);
  }

  function watching(s) {
    return s?.unlocked && s.active === owner && s.wallet?.id === owner && s.chain.stage === "ready" && !s.sync_error
      && !c.paired;
  }
  // An event never credits a payment. Coalesce bursts and perform a new
  // local scan even when the node's last /info count was zero.
  function wake(current) {
    if (current !== scanId || wakeTimer || !watching(c.state())) return;
    wakeTimer = setTimeout(() => {
      wakeTimer = 0;
      if (current !== scanId || !watching(c.state())) return;
      if (checking) { nextWake = Date.now() + 100; wake(current); return; }
      poll(current);
    }, Math.max(0, nextWake - Date.now()));
  }
  async function follow(current) {
    let since = 0;
    while (current === scanId && watching(c.state())) {
      try {
        const signal = await api("/api/payments/events?since=" + since);
        if (current !== scanId || !watching(c.state())) return;
        if (!Number.isSafeInteger(signal.seq) || signal.seq < 0) throw new Error("Invalid event");
        const changed = live !== signal.live || since !== signal.seq;
        since = signal.seq;
        live = signal.live === true;
        if (changed) wake(current);
        await new Promise(resolve => setTimeout(resolve, 100));
      } catch {
        if (current !== scanId) return;
        live = false;
        nextPoll = 0;
        await new Promise(resolve => setTimeout(resolve, 5000));
      }
    }
  }
  async function poll(current) {
    nextWake = Date.now() + (c.state().chain.mode === "full" ? 350 : 750);
    nextPoll = Date.now() + (live ? 3500 : 1250);
    checking = true;
    try {
      const data = await api("/api/payments/incoming");
      if (current !== scanId || !watching(c.state())) return;
      if (data.wallet !== owner || !Array.isArray(data.outputs)) throw new Error("Wallet changed");
      pool = data.outputs;
      lastScan = Date.now();
      coverage = data.complete ? "complete" : "partial";
      poolNote = data.complete ? "Checking the node’s mempool for early payment signals. Pending payments can disappear."
        : "Only part of the mempool was checked. Confirmed payments still come from the wallet.";
    } catch {
      if (current !== scanId || !watching(c.state())) return;
      pool = [];
      coverage = "unavailable";
      poolNote = "Pending payments are unavailable. Showing the last verified wallet history.";
    } finally {
      if (current === scanId) {
        checking = false;
        const s = c.state();
        if (watching(s)) render(s);
      }
    }
  }

  function update(s) {
    const active = s?.unlocked && s.wallet?.id === s.active ? s.active : null;
    if (active !== owner) {
      generation++;
      scanId++;
      clearTimeout(wakeTimer); wakeTimer = nextWake = 0; live = false;
      owner = active;
      previous = index = null;
      incoming = []; connection = ""; coverage = "checking"; lastScan = 0;
      c.onIncoming(null);
      pool = []; invoices = []; events = []; checking = false; nextPoll = 0;
      requested.value = label.value = lookup.value = selected = query = against = poolNote = "";
      lifetime.value = "3600";
      for (const box of toggles) box.checked = true;
      for (const el of [summary, preview, invoiceList, results, compare, watch, monitoring, activity])
        put(el, null, () => []);
    }
    if (!active) return;
    const source = watching(s) ? JSON.stringify([s.app.network, s.chain.mode, s.chain.node_label]) : "";
    if (connection !== source) {
      connection = source;
      scanId++;
      clearTimeout(wakeTimer); wakeTimer = nextWake = 0; live = false;
      checking = false;
      nextPoll = lastScan = 0;
      pool = [];
      coverage = "checking";
      poolNote = "";
      if (source) follow(scanId);
    }
    if (!source) {
      pool = [];
      coverage = "unavailable";
      poolNote = c.paired ? "Read-only session. Showing verified wallet history." :
        "Waiting for wallet sync. Showing the last verified wallet history.";
    } else {
      // The chain's last /info count can be stale, including a stale zero.
      // Alert preferences only silence notifications, never the live balance.
      if (lastScan && Date.now() - lastScan > 8000) {
        pool = [];
        coverage = "unavailable";
        poolNote = "The last pending scan is out of date. Checking again…";
      }
      if (!checking && Date.now() >= nextPoll) {
        if (!poolNote) poolNote = "Checking for pending payments…";
        poll(scanId);
      }
    }
    render(s);
  }
  for (const v of [qpay, qverify, qalert]) v.shown = update;
  c.onState(update);
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden && c.state()?.unlocked) { nextPoll = 0; update(c.state()); }
  });
  return { qpay, qverify, qalert };
}
