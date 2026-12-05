/* The mining calculator on /mining/: a thin UI over calc.js (all arithmetic is there).

   Live inputs come from /v1/info and /v1/stats. When the API does not answer, the calculator
   still works with a network hashrate typed in by hand, and says that the live value is
   unavailable. A BTC or USD value is shown only while the price card is in its "sufficient"
   state with at least moderate confidence; otherwise only QBQ. The device list is filled
   from /data/devices.json, which holds measured entries only (and is empty until there are any). */
import { config, get, listOf, whyUnavailable, html, setHTML, fmtInt, fmtHashrate, fmtDifficulty, fmtDuration, fmtBTC, fmtQBQ, qbq, num } from "./api.js";
import { estimate, electricity, toHashrate, subsidyAt, nextHalvingHeight, HASH_UNITS, PERIODS } from "./calc.js";
import { onPrice, fmtUsd } from "./price.js";

const $ = (id) => document.getElementById(id);
const form = $("calcForm");

if (form) {
  const out = $("calcOut");
  const live = { state: "loading", info: null, fees: null };
  let price = { state: "loading", usable: false };
  let netTouched = false;
  let devices = [];

  const parse = (el) => {
    const t = String(el.value || "").replace(/[\s,]/g, "");
    if (t === "") return null;
    const n = Number(t);
    return Number.isFinite(n) && n >= 0 ? n : NaN;
  };
  const mark = (el, bad) => { if (bad) el.setAttribute("aria-invalid", "true"); else el.removeAttribute("aria-invalid"); };

  function bestUnit(hps) {
    const order = ["TH/s", "GH/s", "MH/s", "kH/s", "H/s"];
    return order.find((u) => hps >= HASH_UNITS[u]) || "H/s";
  }

  function paintLive() {
    const set = (k, text) => { const el = form.querySelector('[data-live="' + k + '"]'); if (el) el.textContent = text; };
    const hint = $("cNetHint"), pill = $("cLiveState");
    if (live.state === "loading") {
      if (pill) pill.textContent = "Checking";
      return;
    }
    if (live.state !== "ok") {
      ["height", "difficulty", "hashrate", "block_time", "subsidy", "fees"].forEach((k) => set(k, "unavailable"));
      if (pill) { pill.textContent = whyUnavailable() === "no_answer" ? "Live data unavailable" : "Pre-launch: no live data"; pill.className = "pill"; }
      if (hint && netTouched === false && $("cNet").dataset.live === "1") { $("cNet").value = ""; delete $("cNet").dataset.live; }
      if (hint && !netTouched) hint.textContent = "The live network hashrate is unavailable. Enter one by hand to calculate.";
      return;
    }
    const i = live.info;
    set("height", fmtInt(i.height));
    set("difficulty", fmtDifficulty(i.difficulty));
    set("hashrate", fmtHashrate(i.hashrate));
    const win = Number.isSafeInteger(i.block_time_window) && i.block_time_window > 0 ? i.block_time_window : null;
    set("block_time", num(i.block_time_avg) > 0 ? fmtDuration(i.block_time_avg) + (win ? " (last " + fmtInt(win) + (win === 1 ? " interval)" : " intervals)") : "") : "not enough blocks yet");
    set("subsidy", qbq(i.subsidy));
    set("fees", live.fees === null ? "unavailable" : qbq(live.fees) + " per block (24 h average)");
    if (pill) { pill.textContent = i.network === "mainnet" ? "Live" : "Live \u00b7 " + (i.network === "testnet" ? "testnet" : i.network === "devnet" ? "devnet" : "unknown network"); pill.className = "pill " + (i.network === "mainnet" ? "ok" : "info"); }
    const h = num(i.hashrate);
    if (!netTouched && h > 0) {
      const unit = bestUnit(h);
      $("cNetUnit").value = unit;
      $("cNet").value = String(Number((h / HASH_UNITS[unit]).toPrecision(6)));
      $("cNet").dataset.live = "1";
      if (hint) hint.textContent = "Live estimate from " + (i.network === "mainnet" ? "the network" : "this " + (i.network === "testnet" ? "testnet" : i.network === "devnet" ? "devnet" : "network")) + ": " + fmtHashrate(h) + ". You can replace it.";
    }
  }

  /* An estimate is not a ledger amount: it is shown with about four significant digits
     (still cut from the whole-qubit figure with integer arithmetic, never rounded up). */
  function est(q) {
    const decimals = q >= 100 * 1e8 ? 2 : q >= 1e8 ? 3 : q >= 1e5 ? 5 : 8;
    return fmtQBQ(q, { maxDecimals: decimals });
  }
  function money(v) { return "$" + v.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 }); }

  function row(name, p, cost, value) {
    const label = { day: "Per day", week: "Per week", month: "Per 30 days" }[name];
    const range = p.low === p.high ? est(p.low) + " QBQ" : est(p.low) + " to " + est(p.high) + " QBQ";
    return html`<tr>
      <th scope="row">${label}</th>
      <td data-label="Expected" class="num">${est(p.expected)} QBQ</td>
      <td data-label="Range (90%)" class="num">${range}</td>
      <td data-label="Electricity" class="num">${cost === null ? "\u2014" : money(cost)}</td>
      ${value ? html`<td data-label="Value of expected" class="num">${value.btc} BTC${value.usd ? html`<br><span class="muted">\u2248 ${value.usd}</span>` : ""}</td>` : ""}
    </tr>`;
  }

  function compute() {
    const mineRaw = parse($("cHash")), netRaw = parse($("cNet")), power = parse($("cPower")), kwh = parse($("cPrice"));
    mark($("cHash"), Number.isNaN(mineRaw)); mark($("cNet"), Number.isNaN(netRaw));
    mark($("cPower"), Number.isNaN(power)); mark($("cPrice"), Number.isNaN(kwh));
    if (!mineRaw) {
      setHTML(out, html`<p class="calc-empty">Enter your hashrate to see an estimate. Nothing is pre-filled: your own measurement is the only honest input.</p>`);
      return;
    }
    if (!netRaw) {
      setHTML(out, html`<p class="calc-empty">${live.state === "ok" ? "Enter a network hashrate." : "The live network hashrate is unavailable. Enter a network hashrate by hand to calculate."}</p>`);
      return;
    }
    const info = live.state === "ok" ? live.info : null;
    const height = info && Number.isSafeInteger(info.height) ? info.height + 1 : 1;
    const liveSubsidy = info && Number.isSafeInteger(info.subsidy) && info.subsidy >= 0 ? info.subsidy : null;
    const subsidy = liveSubsidy !== null ? liveSubsidy : subsidyAt(height);
    const e = estimate({
      hashrate: toHashrate(mineRaw, $("cUnit").value),
      networkHashrate: toHashrate(netRaw, $("cNetUnit").value),
      height, subsidy, feesPerBlock: live.fees || 0,
    });
    if (!e.valid) { setHTML(out, html`<p class="calc-empty">Enter a hashrate and a network hashrate greater than zero.</p>`); return; }
    const el = power !== null && !Number.isNaN(power) && kwh !== null && !Number.isNaN(kwh) ? electricity({ powerW: power, pricePerKwh: kwh }) : null;
    const costs = el ? { day: el.costPerDay, week: el.costPerWeek, month: el.costPerMonth } : { day: null, week: null, month: null };
    const worth = (q) => {
      if (!price.usable) return null;
      const sat = BigInt(q) * BigInt(price.satPerQbq) / 100000000n;
      const usdv = price.fx === "ok" ? Number(sat) / 1e8 * price.btcUsd : null;
      return { btc: fmtBTC(sat), usd: usdv !== null ? fmtUsd(usdv) : null };
    };
    const pct = e.share * 100;
    const shareText = pct >= 0.01 ? pct.toLocaleString("en-US", { maximumFractionDigits: pct >= 10 ? 1 : 3 }) + "%" : "less than 0.01%";
    const d = e.periods.day;
    const none = d.chanceOfNone;
    const noneText = none < 0.0001 ? "under 0.01%" : (none * 100).toLocaleString("en-US", { maximumFractionDigits: none >= 0.1 ? 0 : 2 }) + "%";
    const sharesText = d.shares >= 100 ? fmtInt(Math.round(d.shares)) : d.shares.toLocaleString("en-US", { maximumSignificantDigits: 3 });
    const assumed = [];
    assumed.push(liveSubsidy !== null ? "the live block subsidy of " + qbq(subsidy) : "the scheduled subsidy of " + qbq(subsidy) + " (first era; live value unavailable)");
    assumed.push(live.fees === null ? "no fees (live fee data unavailable)" : "recent fees of " + qbq(live.fees) + " per block");
    assumed.push("one block every 60 seconds on average, the target the difficulty of every block steers to (single blocks vary widely)");
    assumed.push("your hashrate added to the network hashrate you see above");
    assumed.push("every miner following the reference software (rewards are proportional only then)");
    const next = info ? nextHalvingHeight(height) : null;
    const valueHead = price.usable ? html`<th scope="col" class="num">Value of expected</th>` : "";
    const valueNote = price.usable
      ? "Value at the internal market's reference price, which rests on verified trades. It is not a quote, and it changes."
      : "Only QBQ is shown. A BTC or USD value appears here only while the internal market has a reference price backed by sufficient verified trades.";
    setHTML(out, html`
      <div class="calc-kpis">
        <div><span>Your share of the network</span><b class="tnum">${shareText}</b><em>with your hashrate added</em></div>
        <div><span>Shares per day, expected</span><b class="tnum">${sharesText}</b><em>chance of no share in a day: ${noneText}</em></div>
        <div><span>Electricity</span><b class="tnum">${el ? el.kwhPerDay.toLocaleString("en-US", { maximumFractionDigits: 2 }) + " kWh a day" : "\u2014"}</b><em>${el ? "from the power draw you entered" : "enter power draw and price"}</em></div>
      </div>
      <div class="table-wrap"><table class="data calc-table">
        <thead><tr><th scope="col">Period</th><th scope="col" class="num">Expected</th><th scope="col" class="num">Range (90%)</th><th scope="col" class="num">Electricity</th>${valueHead}</tr></thead>
        <tbody>${PERIODS.map(([name]) => row(name, e.periods[name], costs[name], price.usable ? worth(e.periods[name].expected) : null))}</tbody>
      </table></div>
      <p class="t-small calc-note"><b>This is an expectation with a range, not a promise.</b> Mining is probabilistic. The range is the central 90% of a Poisson model of the shares you find; the true spread is wider, because difficulty, network hashrate and fees change and the model ignores them.</p>
      <p class="t-small calc-note">${valueNote}</p>
      <p class="t-caption calc-note">Assumes ${assumed.join("; ")}.${next ? " Next halving at block " + fmtInt(next) + "." : ""} Electricity is a cost you pay whatever you mine; nothing here says mining covers it.</p>`);
  }

  async function loadLive() {
    const [info, stats] = await Promise.all([get("/v1/info", { maxAge: 10000 }), get("/v1/stats?range=24h", { maxAge: 60000 })]);
    if (info.state === "ok" && Number.isSafeInteger(info.data.height)) {
      live.state = "ok"; live.info = info.data; live.fees = null;
      if (stats.state === "ok") {
        // a point is a group of blocks and its `fees` is the sum over the group: divide by the blocks covered
        const pts = listOf(stats.data, "points").items.filter((p) => p && Number.isSafeInteger(p.fees) && p.fees >= 0 && Number.isSafeInteger(p.height));
        if (pts.length) {
          const first = pts.length > 1 ? Math.max(1, pts[1].height - pts[0].height) : 1;
          const blocks = first + (pts[pts.length - 1].height - pts[0].height);
          live.fees = Math.floor(pts.reduce((a, p) => a + p.fees, 0) / Math.max(1, blocks));
        }
      }
    } else { live.state = "unavailable"; live.info = null; live.fees = null; }
    paintLive();
    compute();
  }

  async function loadDevices() {
    const sel = $("cDevice"), hint = $("cDeviceHint");
    let list = [];
    try {
      const r = await fetch("/data/devices.json?v=" + encodeURIComponent(config.version || ""), { credentials: "omit" });
      if (r.ok) { const j = await r.json(); if (j && Array.isArray(j.devices)) list = j.devices; }
    } catch (e) { list = []; }
    devices = list.filter((d) => d && typeof d.name === "string" && num(d.hashrate_hs) > 0 && typeof d.source === "string" && d.source);
    if (!devices.length) {
      setHTML(sel, html`<option value="">No measured devices yet</option>`);
      sel.disabled = true;
      if (hint) hint.textContent = "Device figures are added only from measurements with a named source. Until then, enter your own hashrate.";
      return;
    }
    setHTML(sel, html`<option value="">My own figures</option>${devices.map((d, i) => html`<option value="${i}">${d.name}</option>`)}`);
    sel.disabled = false;
    if (hint) hint.textContent = "Measured devices. Each entry names its source in /data/devices.json.";
  }

  $("cDevice").addEventListener("change", () => {
    const d = devices[Number($("cDevice").value)];
    if (!d) return;
    const h = num(d.hashrate_hs), unit = bestUnit(h);
    $("cUnit").value = unit;
    $("cHash").value = String(Number((h / HASH_UNITS[unit]).toPrecision(6)));
    if (num(d.power_w) > 0) $("cPower").value = String(num(d.power_w));
    compute();
  });
  $("cNet").addEventListener("input", () => { netTouched = true; });
  $("cNetUnit").addEventListener("change", () => { netTouched = true; });
  form.addEventListener("input", compute);
  form.addEventListener("change", compute);
  form.addEventListener("submit", (e) => { e.preventDefault(); compute(); });

  onPrice((s) => { price = s; compute(); });
  paintLive();
  compute();
  loadDevices();
  loadLive();
  setInterval(() => { if (!document.hidden) loadLive(); }, 60000);
  // follow the header's status check at once when the DNA goes away or comes back
  window.addEventListener("qbq-info", (e) => { if ((live.state === "ok") !== !!e.detail) loadLive(); });
}
