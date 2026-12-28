// A planner only. The native wallet performs every review and signs locally.
// All values handed to the wallet are integer units. Display conversions
// never change them, including when a new exchange rate arrives.
const SCALE = 100000000n;
const CAP = 2100000000000000n;
const positive = n => Number.isSafeInteger(n) && n > 0 && n <= Number(CAP);
const amount = n => n > 0n && n <= CAP ? Number(n) : null;
const balance = n => n === 0 || positive(n) ? n : null;

export function ticketAmount(text, fxCents = null) {
  const match = /^(?:(\d{1,16})(?:\.(\d{0,8}))?|\.(\d{1,8}))$/.exec(text.trim());
  if (!match) return null;
  const units = BigInt(match[1] || 0) * SCALE + BigInt((match[2] || match[3] || "").padEnd(8, "0"));
  if (fxCents === null) return amount(units);
  return positive(fxCents) ? amount(units * 100n / BigInt(fxCents)) : null;
}

function decimal(n, digits = 8) {
  const str = n.toString().padStart(digits + 1, "0");
  return (str.slice(0, -digits) + "." + str.slice(-digits)).replace(/\.?0+$/, "");
}
function price(n, d, digits) {
  const v = (n * 10n ** BigInt(digits) + d / 2n) / d;
  return v === 0n ? "<" + decimal(1n, digits) : decimal(v, digits);
}

export function ticketChoice(rows, side, owned, quantity = null, total = null) {
  const exclude = new Set(owned.map(o => typeof o === "string" ? o : o.id));
  const target = side === "buy" ? "sell" : "buy";
  let best = null;
  for (const row of rows) {
    if (row.side !== target || exclude.has(row.id) || !positive(row.btc_sats) || !positive(row.qbq_qubits) ||
      (quantity !== null && row.qbq_qubits !== quantity) || (total !== null && row.btc_sats !== total)) continue;
    if (best) {
      const diff = BigInt(row.btc_sats) * BigInt(best.qbq_qubits) - BigInt(best.btc_sats) * BigInt(row.qbq_qubits);
      if (side === "buy" ? diff >= 0n : diff <= 0n) continue;
    }
    best = row;
  }
  return best;
}

export function createQuoteTicket({onList, onInspect, downloadLink}) {
  const wallet = typeof onList === "function";
  let side = "buy", quick = false, dollars = false, disposed = false;
  let total = null, pinned = null, best = null, match = null;
  let data = {rows:[], owned:[]};
  const el = (tag, cls = "", text = "") => {
    const node = document.createElement(tag);
    if (cls) node.className = "xtt-" + cls;
    node.textContent = text;
    return node;
  };
  const box = (cls, ...kids) => {
    const node = el("div", cls);
    node.append(...kids);
    return node;
  };
  function button(text, click, cls = "") {
    const node = el("button", cls, text);
    node.type = "button";
    node.addEventListener("click", () => { if (!disposed && !node.disabled) click(); });
    return node;
  }
  const toggle = (nodes, index) => nodes.forEach((node, i) => node.setAttribute("aria-pressed", String(i === index)));
  const modes = ["Trade","Quick Swap"].map((text, i) => button(text, () => { quick = !!i; paint(); }));
  const sides = ["Buy QBQ","Sell QBQ"].map((text, i) => button(text, () => {
    if (i === Number(side === "sell")) return;
    side = i ? "sell" : "buy";
    quantity.value = "";
    setBTC(null);
    paint();
  }, i ? "sell" : "buy"));
  const root = el("section");
  root.className = "xt-ticket";
  root.setAttribute("aria-label", "Quote planner");
  const heading = el("strong", "heading");
  const funds = el("span", "funds");
  function input(label) {
    const node = el("input");
    node.type = "text";
    node.inputMode = "decimal";
    node.autocomplete = "off";
    node.spellcheck = false;
    node.maxLength = 25;
    node.placeholder = "0.00";
    node.setAttribute("aria-label", label);
    return node;
  }
  const quantity = input("Amount in QBQ"), gross = input("Total in BTC");
  const prices = ["BTC","USD"].map((name, i) => button(name, () => {
    if (dollars === !!i) return;
    dollars = !!i;
    setBTC(total);
    paint();
  }));
  const output = el("strong", "unit", "—"), equivalent = el("span", "equivalent");
  const hint = el("span", "hint");
  const canFund = () => wallet && typeof data.onFund === "function";
  const grossBalance = () => balance(side === "buy" ? data.balanceBTC : data.balanceQBQ);
  function available() {
    const key = side === "buy" ? "balanceMaxBTC" : "balanceMaxQBQ";
    const gross = grossBalance();
    // Older read-only planners use the gross balance. A funding ticket must
    // never turn a missing fee estimate into a suggestion to spend everything.
    if (!canFund() && !(key in data)) return gross;
    const net = balance(data[key]);
    return net !== null && gross !== null && net > gross ? null : net;
  }
  const setBTC = value => {
    total = value;
    if (dollars && !positive(data.fxCents)) dollars = false;
    pinned = dollars && value ? data.fxCents : null;
    // Round the USD budget upwards at eight places, preserving the exact BTC.
    gross.value = !value ? "" : decimal(pinned ? (BigInt(value) * BigInt(pinned) + 99n) / 100n : BigInt(value));
  };
  function percent(n) {
    const net = available();
    if (!positive(net)) return;
    const portion = amount(BigInt(net) * BigInt(n) / 100n);
    if (side === "buy") setBTC(portion);
    else quantity.value = portion ? decimal(BigInt(portion)) : "";
    paint();
  }
  const maxQ = button("Max", () => percent(100), "max");
  const maxB = button("Max", () => percent(100), "max");
  const steps = [10,30,50,75,100];
  const presets = steps.map(n => button(n + "%", () => percent(n)));
  const budget = box("budget", ...presets);
  const bestBtn = button("", () => {
    if (!data.ready || !best) return;
    // A whole quote has fixed amounts. Never present part of a lot as fillable.
    quantity.value = decimal(BigInt(best.qbq_qubits));
    setBTC(best.btc_sats);
    paint();
  }, "best");
  const expiry = el("select");
  expiry.setAttribute("aria-label", "Quote lifetime");
  for (const [seconds, label] of [[3600,"1 hour"],[86400,"24 hours"],[604800,"7 days"],[2592000,"30 days"]]) {
    const option = el("option", "", label);
    option.value = String(seconds);
    expiry.append(option);
  }
  expiry.value = "86400";
  const expires = box("expiry", el("span", "", "Expires in"), expiry);
  const info = el("p", "info");
  info.setAttribute("role","status");
  const draft = () => ({side, qbq_qubits:ticketAmount(quantity.value), btc_sats:total, ttl:Number(expiry.value)});
  const existing = button("List existing lock", () => {
    if (wallet && !quick && data.ready && !data.busy) onList(draft());
  }, "existing");
  const submit = button("List existing lock", () => {
    if (!data.ready || data.busy) return;
    if (quick) {
      if (match && typeof onInspect === "function") onInspect(match);
    } else if (canFund()) data.onFund(draft());
    else if (wallet) onList(draft());
  }, "action");
  // Public navigation belongs to the embedding site or extension, never the wallet.
  const download = downloadLink || el("span");
  if (downloadLink) downloadLink.classList.add("xtt-action");
  const conversion = box("line", hint);
  root.append(
    box("seg", ...modes),
    box("line", heading, funds),
    box("seg", ...sides),
    box("input", box("line", el("span", "", "Amount"), el("b", "", "QBQ")), box("row", quantity, maxQ)),
    box("input", box("line", el("span", "", "Total"), box("currency", ...prices)), box("row", gross, maxB)),
    budget, conversion,
    box("price", box("line", el("span", "", "Price per QBQ"), bestBtn), output, equivalent),
    expires, info, box("footer", submit, existing, download)
  );
  quantity.addEventListener("input", paint);
  gross.addEventListener("input", () => {
    pinned = dollars && gross.value.trim() ? data.fxCents : null;
    total = dollars && !pinned ? null : ticketAmount(gross.value, pinned);
    paint();
  });

  function paint() {
    if (disposed) return;
    toggle(modes, Number(quick));
    toggle(sides, Number(side === "sell"));
    toggle(prices, Number(dollars));
    const q = ticketAmount(quantity.value);
    const fx = positive(data.fxCents) ? data.fxCents : null;
    const buy = side === "buy", net = available(), fundsKnown = positive(net);
    const funding = !quick && canFund(), limit = net ?? grossBalance();
    const source = buy ? total : q;
    const over = limit !== null && source !== null && source > limit;
    const invalid = (quantity.value.trim() && (!q || q < 100000)) || (gross.value.trim() && (!total || total < 2000));
    const actionable = data.ready && !data.busy;
    best = data.ready ? ticketChoice(data.rows,side,data.owned) : null;
    match = quick && best && !invalid && (q || total) ? ticketChoice(data.rows,side,data.owned,q,total) : null;
    heading.textContent = quick ? "Find a whole quote" : "Plan a quote";
    const unit = buy ? " BTC" : " QBQ";
    funds.textContent = net !== null ? decimal(BigInt(net)) + unit + (funding ? " after fee" : " available") :
      funding ? "Balance checked at review" : "";
    maxQ.hidden = !fundsKnown || buy;
    maxB.hidden = !fundsKnown || !buy;
    budget.hidden = !fundsKnown;
    presets.forEach((btn,i) => btn.setAttribute("aria-pressed", String(fundsKnown && source !== null &&
      BigInt(source) === BigInt(net) * BigInt(steps[i]) / 100n)));
    prices[1].disabled = !fx;
    prices[1].title = fx ? "Enter a USD equivalent" : "A current dollar rate is unavailable";
    gross.setAttribute("aria-label", "Total in " + (dollars ? "USD" : "BTC"));
    bestBtn.textContent = buy ? "Use best ask" : "Use best bid";
    bestBtn.disabled = !best;
    bestBtn.title = "Copy both amounts from the best whole quote";
    const rate = pinned || fx;
    output.textContent = q && total ? price(BigInt(total),BigInt(q),12) + " BTC" : "—";
    equivalent.textContent = q && total && rate ? "≈ $" + price(BigInt(total)*BigInt(rate), BigInt(q)*100n,8) : "";
    hint.textContent = invalid ? "Minimum 0.001 QBQ and 0.00002 BTC. Use up to 8 decimals." :
      dollars && total ? decimal(BigInt(total)) + " BTC" + (pinned !== fx ? " · Rate held" : "") :
      total && fx ? "≈ $" + price(BigInt(total)*BigInt(fx),SCALE*100n, 2) : "";
    if (!invalid && over) hint.textContent = funding && net !== null ?
      "Above the amount available after the funding fee." : "Above available balance.";
    conversion.hidden = !hint.textContent;
    expires.hidden = quick;
    info.textContent = quick ? "Only exact whole quotes can be inspected. Mainnet swaps are unavailable." :
      funding ? (buy ? "Review checks your Bitcoin address with Blockstream. " : "") +
        "Real owner-only lock. No trade settlement or early unlock." :
      wallet ? "Only existing time locks qualify. Listing does not move funds or execute a swap." :
      "Read-only calculator. Review an existing time lock in the Windows wallet. No settlement here.";
    submit.hidden = !quick && !wallet;
    existing.hidden = !funding;
    existing.disabled = !actionable || !!invalid;
    submit.disabled = !actionable || !!invalid || (funding && (!q || !total || over)) ||
      (quick && (!match || typeof onInspect !== "function"));
    submit.textContent = funding ? "Review lock" : !quick ? "List existing lock" : match ? "Inspect matching quote" :
      !data.ready ? "Quotes unavailable" : !q && !total ? "Enter an amount" : "No exact match";
    download.hidden = quick || wallet || !downloadLink;
  }
  paint();
  return {
    root,
    update(next) {
      if (disposed) return;
      data = {...next, owned:next.owned || [], rows:next.rows || []};
      // Drop an unavailable display unit, preserving the exact BTC entered.
      if (dollars && !positive(data.fxCents) && (total || !gross.value.trim())) {
        dollars = false;
        setBTC(total);
      }
      paint();
    },
    dispose() {
      disposed = true;
      data = {};
      best = match = total = pinned = null;
      root.replaceChildren();
    }
  };
}
