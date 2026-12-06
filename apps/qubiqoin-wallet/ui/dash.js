/* QUBIQOIN Wallet: the full-screen dashboard.

   One button opens it, Esc closes it. It is meant to be read from across a room and to be
   left open on a rig for days: big figures, charts that are drawn only when their data
   changes, no work at all while the window is hidden. The "kiosk" look makes it dark, larger
   and calmer, hides the controls until the pointer moves, keeps the screen on if asked, and
   moves the whole picture by a few pixels every few minutes so nothing burns into a screen.

   Every figure is real data, and says where it comes from: "measured by your miner", "from
   your DNA", "read through NVML". What is computed from real data (expected earnings, when a
   payout matures) is labelled an estimate. Nothing is shown in place of what is missing. */

import { LineChart, BarChart, Gauge, quiet } from "/ui/charts.js";
import { neuralMap, linesCaption, countryList, sizeBars } from "/ui/netmap.js";
import { estimate, TARGET_SPACING } from "/assets/calc.js";
import * as live from "/ui/live.js";

export function initDash(ctx) {
  const { h, icon, put, setText, hashrate, int, qbq, duration, bytes } = ctx;
  let root = null, open = false, kiosk = false, wake = null, shiftTimer = 0, clockTimer = 0, idleTimer = 0, savedTheme = null;
  let ui = null, lastData = null, gpuSeen = 0;

  const compact = (n) => {
    if (n === null || n === undefined || !isFinite(n)) return "-";
    const u = ["", "k", "M", "G", "T", "P", "E"];
    let v = Number(n), i = 0;
    while (Math.abs(v) >= 1000 && i < u.length - 1) { v /= 1000; i++; }
    return (i === 0 ? String(Math.round(v)) : v.toFixed(v >= 100 ? 0 : v >= 10 ? 1 : 2)) + (u[i] ? " " + u[i] : "");
  };
  /* An amount readable from a distance: at most four decimals, cut (never rounded up). The
     whole amount is in the element's title. */
  const q4 = (q) => { const s = qbq(q), i = s.indexOf("."); return i >= 0 && s.length - i > 5 ? s.slice(0, i + 5) : s; };
  const amountEl = (q) => h("b", { text: q === null || q === undefined ? "-" : q4(q), title: q === null || q === undefined ? null : qbq(q) + " QBQ" });
  const ago = (secs) => (secs < 60 ? Math.max(0, Math.round(secs)) + " s ago" : duration(secs) + " ago");
  const about = (secs) => "about " + (secs < 90 ? Math.max(1, Math.round(secs)) + " s" : secs < 5400 ? Math.round(secs / 60) + " min" : (secs / 3600).toFixed(1) + " h");

  function tile(label, id, src, cls) {
    return h("div", { class: "dk-tile" + (cls ? " " + cls : ""), id: "dk-" + id },
      h("span", { class: "dk-label", text: label }), h("b", { class: "dk-value", id: "dkv-" + id, text: "-" }),
      h("span", { class: "dk-src", id: "dks-" + id, text: src }));
  }
  function panel(title, src, ...kids) {
    return h("section", { class: "dk-panel" }, h("header", null, h("h3", { text: title }), src ? h("span", { class: "dk-src", text: src }) : null), ...kids);
  }

  function build() {
    const mine = new LineChart({ label: "Your hashrate over the last hours, as your miner measured it", format: (v) => hashrate(v).replace(" ", "\u202f"), empty: "Your miner has not reported a hashrate yet" });
    const perSec = (v) => { const c = compact(v); return /[a-zA-Z]$/.test(c) ? c + "H/s" : c + " H/s"; };
    const net = new LineChart({ label: "Network hashrate and difficulty over time, from your DNA", format: perSec, format2: (v) => compact(v), empty: "Your DNA has no statistics yet" });
    const blocks = new BarChart({ label: "Seconds between the last blocks; blocks that pay you are highlighted", target: TARGET_SPACING });
    const g = { temp: new Gauge({ name: "temperature" }), power: new Gauge({ name: "power" }), fan: new Gauge({ name: "fan" }), load: new Gauge({ name: "load" }) };
    const tempLine = new LineChart({ label: "GPU temperature over time", format: (v) => Math.round(v) + "\u00b0C", zero: false, area: false, empty: "No temperature yet" });
    const map = neuralMap({ big: true });
    const rangeSeg = h("div", { class: "seg dk-seg", role: "group", "aria-label": "Range of the network chart" });
    const kioskBtn = h("button", { class: "btn btn-sm", type: "button", id: "dkKiosk", "aria-pressed": "false" }, icon("eye"), h("span", { text: "Kiosk" }));
    const wakeBtn = h("button", { class: "btn btn-sm", type: "button", id: "dkWake", "aria-pressed": "false", title: "Keeps the screen from turning off while the dashboard is open" }, icon("power"), h("span", { text: "Keep screen on" }));
    const exitBtn = h("button", { class: "btn btn-sm", type: "button", id: "dkExit", title: "Leave the dashboard (Esc)" }, icon("x"), h("span", { text: "Exit" }), h("span", { class: "kbd", text: "Esc" }));
    kioskBtn.addEventListener("click", () => setKiosk(!kiosk));
    wakeBtn.addEventListener("click", () => setWake(!wantWake));
    exitBtn.addEventListener("click", hide);
    const el = h("div", { class: "dash", id: "dash", role: "dialog", "aria-modal": "true", "aria-label": "Dashboard", hidden: true },
      h("div", { class: "dk-frame", id: "dkFrame" },
        h("header", { class: "dk-head" },
          h("img", { class: "dk-mark", src: "/assets/brand/qubiqoin-tile-blue.svg", alt: "", width: "34", height: "34" }),
          h("div", { class: "dk-brand" }, h("b", { text: "QUBIQOIN" }), h("span", { id: "dkNet", text: "" })),
          h("span", { class: "dk-state", id: "dkState" }),
          h("span", { class: "spacer" }),
          h("span", { class: "dk-clock", id: "dkClock" }),
          h("div", { class: "dk-ctl" }, kioskBtn, wakeBtn, exitBtn)),
        h("div", { class: "dk-kpis" },
          tile("Your hashrate", "rate", "measured by your miner", "accent"),
          tile("Network hashrate", "net", "estimate of your DNA"),
          tile("Your share", "share", "estimate"),
          tile("Block height", "height", "verified by this wallet", "height"),
          tile("Connected DNA", "peers", ""),
          tile("Mempool", "pool", "from your DNA")),
        h("div", { class: "dk-grid" },
          panel("Your hashrate", "measured by your miner, kept in this window for 6 hours", h("div", { class: "dk-chart" }, mine.canvas), h("p", { class: "dk-note", id: "dkMineNote" })),
          h("section", { class: "dk-panel dk-map-panel" }, h("header", null, h("h3", { text: "DNA Map" }), h("span", { class: "dk-src", id: "dkMapSrc", text: "" })),
            h("div", { class: "dk-map" }, map.root), h("p", { class: "dk-note", id: "dkMapCap" }),
            h("div", { class: "dk-map-foot" }, h("ol", { class: "nm-list dk-countries", id: "dkCountries" }), h("p", { class: "dk-credit", id: "dkCredit" }))),
          panel("Network hashrate and difficulty", "from your DNA (GET /v1/stats)", rangeSeg, h("div", { class: "dk-chart" }, net.canvas),
            h("p", { class: "dk-legend" }, h("i", { class: "sw c1" }), "hashrate (left)", h("i", { class: "sw c2 dash" }), "difficulty (right)")),
          panel("Time between blocks", "the last 60 blocks, from their headers", h("div", { class: "dk-chart" }, blocks.canvas),
            h("p", { class: "dk-legend" }, h("i", { class: "sw acc" }), "pays your mining address", h("i", { class: "sw c4" }), "others", h("span", { id: "dkBlocksNote" }))),
          h("section", { class: "dk-panel dk-gpu" }, h("header", null, h("h3", { text: "Graphics card" }), h("span", { class: "dk-src", text: "read through NVML, read-only" })),
            h("div", { class: "dk-gpu-name", id: "dkGpuName" }),
            h("div", { class: "dk-gauges" }, g.temp.canvas, g.power.canvas, g.fan.canvas, g.load.canvas),
            h("div", { class: "dk-gpu-rows", id: "dkGpuRows" }), h("div", { class: "dk-chart sm" }, tempLine.canvas), h("p", { class: "dk-note", id: "dkGpuNote" })),
          h("section", { class: "dk-panel dk-rewards" }, h("header", null, h("h3", { text: "Rewards" }), h("span", { class: "dk-src", text: "from the chain and your wallet" })),
            h("div", { id: "dkRewards" })),
          h("section", { class: "dk-panel dk-earn" }, h("header", null, h("h3", { text: "Expected earnings" }), h("span", { class: "tag dk-est", text: "Estimate" })),
            h("div", { id: "dkEarn" }), h("div", { class: "dk-rows", id: "dkUptime" })),
          h("section", { class: "dk-panel dk-live" }, h("header", null, h("h3", { text: "Live" }), h("span", { class: "dk-src", text: "real events only" })),
            h("ol", { class: "dk-feed", id: "dkFeed" })))));
    document.body.appendChild(el);
    for (const [k, t] of [["1h", "1 h"], ["24h", "24 h"], ["7d", "7 d"]]) {
      rangeSeg.appendChild(h("button", { type: "button", "aria-pressed": live.currentRange() === k ? "true" : "false", text: t, data: { r: k }, on: { click: () => { live.setRange(k); for (const b of rangeSeg.children) b.setAttribute("aria-pressed", b.dataset.r === k ? "true" : "false"); } } }));
    }
    el.addEventListener("pointermove", wakeControls, { passive: true });
    return { el, mine, net, blocks, g, tempLine, map, $: (id) => el.querySelector("#" + id) };
  }

  /* ------------------------------------------------------------ open, close, kiosk */

  function show() {
    if (open) return;
    if (!ui) ui = build();
    root = ui.el;
    root.hidden = false; open = true;
    document.documentElement.classList.add("dash-open");
    live.want("dashboard", 4000);
    // Full screen needs a click or a key press of a person; otherwise the overlay fills the window.
    const gesture = !navigator.userActivation || navigator.userActivation.isActive;
    if (gesture && document.documentElement.requestFullscreen && !document.fullscreenElement) document.documentElement.requestFullscreen().catch(() => {});
    clockTimer = setInterval(tickClock, 5000); tickClock();
    paintWake();
    render(ctx.state());
    if (live.current()) renderData(live.current());
    ui.$("dkExit").focus({ preventScroll: true });
  }
  function hide() {
    if (!open) return;
    open = false;
    root.hidden = true;
    document.documentElement.classList.remove("dash-open");
    live.want("dashboard", null);
    clearInterval(clockTimer); clockTimer = 0;
    setKiosk(false); setWake(false);
    if (document.fullscreenElement && document.exitFullscreen) document.exitFullscreen().catch(() => {});
    const b = document.getElementById("dashBtn");
    if (b) b.focus({ preventScroll: true });
  }
  function setKiosk(on) {
    kiosk = !!on;
    if (!root) return;
    root.classList.toggle("kiosk", kiosk);
    ui.$("dkKiosk").setAttribute("aria-pressed", kiosk ? "true" : "false");
    const html = document.documentElement;
    if (kiosk && savedTheme === null) { savedTheme = html.getAttribute("data-theme") || ""; html.setAttribute("data-theme", "dark"); }
    if (!kiosk && savedTheme !== null) { if (savedTheme) html.setAttribute("data-theme", savedTheme); else html.removeAttribute("data-theme"); savedTheme = null; }
    clearInterval(shiftTimer); shiftTimer = 0;
    ui.$("dkFrame").style.transform = "";
    if (kiosk) {
      // A few pixels every three minutes, so no edge stays lit in the same place for days.
      shiftTimer = setInterval(() => {
        const dx = Math.round((Math.random() - 0.5) * 8), dy = Math.round((Math.random() - 0.5) * 8);
        ui.$("dkFrame").style.transform = "translate(" + dx + "px, " + dy + "px)";
      }, 180000);
      wakeControls();
    } else root.classList.remove("idle");
  }
  /* In kiosk mode the controls and the pointer go away after a few quiet seconds. */
  function wakeControls() {
    if (!root) return;
    root.classList.remove("idle");
    clearTimeout(idleTimer);
    if (kiosk) idleTimer = setTimeout(() => root.classList.add("idle"), 3500);
  }
  /* The screen stays on while the dashboard is open, if asked. The system drops the lock when
     the window is hidden; it is asked for again when the window is back. */
  let wantWake = false;
  async function setWake(on) {
    wantWake = !!on;
    if (on && navigator.wakeLock && !wake) {
      try {
        wake = await navigator.wakeLock.request("screen");
        wake.addEventListener("release", () => { wake = null; paintWake(); });
      } catch (e) { wake = null; }
    } else if (!on && wake) { try { await wake.release(); } catch (e) { /* already released */ } wake = null; }
    paintWake();
  }
  function paintWake() {
    if (!ui) return;
    const b = ui.$("dkWake");
    b.setAttribute("aria-pressed", wantWake ? "true" : "false");
    b.hidden = !navigator.wakeLock;
  }
  document.addEventListener("visibilitychange", () => { if (open && !document.hidden && wantWake && !wake) setWake(true); });
  document.addEventListener("keydown", (e) => {
    if (open && e.key === "Escape") { e.preventDefault(); e.stopImmediatePropagation(); hide(); }
  }, true);
  // Esc in real full screen ends full screen first; the dashboard leaves with it.
  document.addEventListener("fullscreenchange", () => { if (open && !document.fullscreenElement) hide(); });
  function tickClock() {
    const d = new Date(), p = (x) => String(x).padStart(2, "0");
    setText(ui.$("dkClock"), p(d.getHours()) + ":" + p(d.getMinutes()));
  }

  /* ------------------------------------------------------------ what is shown */

  function render(S) {
    if (!open || !S || !ui) return;
    const $ = ui.$, m = S.miner, ch = S.chain, full = ch.mode === "full";
    setText($("dkNet"), S.app.devnet ? "Devnet: test coins, no value" : S.app.network === "mainnet" ? "Mainnet" : S.app.network_name);
    put($("dkState"), [ch.stage, ch.stage_text, ch.progress, m.phase_words], () => [
      h("span", { class: "dk-dot " + (ch.stage === "ready" ? "ok" : ch.stage === "failed" ? "bad" : "warn") }),
      h("span", { text: (full ? "Full DNA: " : "Light DNA: ") + ch.stage_text + (ch.progress !== null && ch.stage === "verifying" ? " (" + Math.round(ch.progress * 100) + " %)" : "") }),
      h("span", { class: "dk-sep", text: "\u00b7" }),
      h("span", { text: "Miner: " + m.phase_words })]);

    // Figures.
    setText($("dkv-rate"), m.hashrate_hs ? hashrate(m.hashrate_hs) : m.phase === "mining" ? "measuring" : "-");
    setText($("dks-rate"), m.hashrate_hs ? "measured by your miner" + (m.devices.length ? " on " + m.devices.join(", ") : "") : "no hashrate while the miner is not searching");
    setText($("dkv-net"), ch.hashrate ? hashrate(ch.hashrate) : "-");
    const e = m.hashrate_hs && ch.hashrate ? estimate({ hashrate: m.hashrate_hs, networkHashrate: ch.hashrate, includesOwn: true, height: (ch.height || 0) + 1, subsidy: ch.subsidy }) : null;
    setText($("dkv-share"), e && e.valid ? (e.share * 100).toFixed(e.share < 0.01 ? 3 : 1) + " %" : "-");
    setText($("dkv-height"), ch.height === null ? "-" : int(ch.height));
    setText($("dks-height"), ch.stage === "ready" ? "verified by this wallet" : ch.stage_text);
    if (full) {
      setText($("dkv-peers"), ch.dna.outbound === null && ch.dna.inbound === null ? "-" : int((ch.dna.outbound || 0) + (ch.dna.inbound || 0)));
      setText($("dks-peers"), (ch.dna.outbound ?? 0) + " outgoing, " + (ch.dna.inbound ?? 0) + " incoming");
    } else {
      setText($("dkv-peers"), ch.peers === null ? "-" : int(ch.peers));
      setText($("dks-peers"), "peers of the node you read from");
    }
    const mp = lastData && lastData.mempool;
    setText($("dkv-pool"), mp && mp.count !== null ? int(mp.count) : ch.mempool_count === null ? "-" : int(ch.mempool_count));
    setText($("dks-pool"), mp && mp.bytes !== null ? bytes(mp.bytes) + " waiting, from your DNA" : "transactions waiting, from your DNA");

    // Your hashrate over time (this window only).
    const pts = live.history.hashrate;
    ui.mine.set([{ points: pts.slice(-1500) }], m.phase === "mining" ? "The first measurement arrives a few seconds after the search starts" : "Start mining to measure your hashrate");
    const span = pts.length ? (Date.now() - pts[0][0]) / 1000 : 0;
    setText($("dkMineNote"), pts.length > 1 ? "Kept since this window opened: " + duration(span) + " of measurements, one every report of the miner." : "");

    renderGpu(S);
    renderRewards(S, e);
    renderUptime(S);
  }

  function renderGpu(S) {
    const $ = ui.$, m = S.miner;
    const cards = (m.gpus || []).slice().sort((a, b) => (b.mining === true) - (a.mining === true));
    const c = cards[0];
    if (m.telemetry_at) gpuSeen = Date.now();
    if (!c) {
      setText($("dkGpuName"), "");
      for (const k of ["temp", "power", "fan", "load"]) ui.g[k].set(null, 1, "-", null);
      put($("dkGpuRows"), null, () => []);
      ui.tempLine.set([{ points: [] }], "");
      const running = !["stopped", "error"].includes(m.phase);
      setText($("dkGpuNote"), !running ? "The miner reads the card while it runs. Start mining to see it." : "No NVIDIA card telemetry: the driver's NVML was not found, or the card is not an NVIDIA card (AMD and Intel cards are not read).");
      return;
    }
    setText($("dkGpuName"), c.name + (c.mining === true ? " \u00b7 mining" : c.mining === false ? " \u00b7 not used by this miner" : ""));
    const t = c.temperature_c;
    ui.g.temp.set(t, 100, t === null ? "-" : t + "\u00b0C", t >= 88 ? "bad" : t >= 80 ? "warn" : "ok");
    ui.g.power.set(c.power_w, c.power_limit_w || Math.max(c.power_w || 0, 1), c.power_w === null ? "-" : Math.round(c.power_w) + " W", "accent");
    ui.g.fan.set(c.fan_percent, 100, c.fan_percent === null ? "-" : c.fan_percent + " %", "c2");
    ui.g.load.set(c.utilization_gpu_percent, 100, c.utilization_gpu_percent === null ? "-" : c.utilization_gpu_percent + " %", "accent");
    put($("dkGpuRows"), [c.clock_sm_mhz, c.clock_mem_mhz, c.memory_used_mib, c.memory_total_mib, c.power_limit_w, cards.length], () => [
      row("SM clock", c.clock_sm_mhz === null ? "-" : int(c.clock_sm_mhz) + " MHz"),
      row("Memory clock", c.clock_mem_mhz === null ? "-" : int(c.clock_mem_mhz) + " MHz"),
      row("Memory used", c.memory_used_mib === null ? "-" : (c.memory_used_mib / 1024).toFixed(1) + " of " + (c.memory_total_mib / 1024).toFixed(0) + " GiB"),
      row(cards.length > 1 ? "Other NVIDIA cards" : "Power limit", cards.length > 1 ? String(cards.length - 1) : c.power_limit_w === null ? "-" : Math.round(c.power_limit_w) + " W")]);
    const hist = live.history.gpus[String(c.index)];
    ui.tempLine.set([{ points: hist ? hist.temperature.slice(-1500) : [] }], "Temperature over time appears after a few readings");
    setText($("dkGpuNote"), "Readings of the miner every few seconds; nothing on the card is changed.");
  }
  function row(k, v) { return h("div", { class: "dk-row" }, h("span", { text: k }), h("b", { text: v })); }

  function renderRewards(S, e) {
    const $ = ui.$, w = S.wallet, acct = S.miner_account, ch = S.chain, m = S.miner;
    const spacing = ch.block_time_avg || TARGET_SPACING;
    const mi = w ? w.mining : null;
    put($("dkRewards"), [acct, mi ? [mi.immature, mi.spendable, mi.payouts] : null, w ? w.next_height : null, Math.round(spacing / 5), !!w, m.blocks, m.accepted_shares, lastData ? lastData.blocks : null], () => {
      const out = [];
      const mineBlocks = lastData && Array.isArray(lastData.blocks) ? lastData.blocks.filter((b) => b.mine).length : null;
      out.push(h("div", { class: "dk-big3" },
        h("div", null, h("span", { text: "Unpaid credits" }), amountEl(acct ? acct.unpaid : null), h("small", { text: acct && acct.next_payout_height && ch.height !== null ? "eligible at block " + int(acct.next_payout_height) + (acct.next_payout_height > ch.height ? ", " + about((acct.next_payout_height - ch.height) * spacing) + " (estimate)" : "") : "from your DNA" })),
        h("div", null, h("span", { text: "Immature" }), amountEl(mi ? mi.immature_total : null), h("small", { text: mi ? mi.immature.length + (mi.immature.length === 1 ? " payout maturing" : " payouts maturing") : "unlock to see" })),
        h("div", null, h("span", { text: "Spendable" }), amountEl(mi ? mi.spendable : null), h("small", { text: mi ? mi.payouts + " payouts so far" : "unlock to see" }))));
      if (mi && mi.immature.length) {
        const list = mi.immature.slice(0, 4).map((x) => {
          const left = Math.max(0, x.spendable_at - w.next_height), f = mi.maturity ? 1 - Math.min(1, left / mi.maturity) : 0;
          const bar = h("i"); bar.style.transform = "scaleX(" + f.toFixed(3) + ")";
          return h("li", null, h("span", { text: q4(x.value) + " QBQ" }), h("span", { class: "dk-mbar" }, bar),
            h("small", { text: left === 0 ? "spendable now" : left + (left === 1 ? " block" : " blocks") + " (" + about(left * spacing) + ", estimate)" }));
        });
        out.push(h("ol", { class: "dk-mature" }, list));
      } else if (!w) out.push(h("p", { class: "dk-note", text: "The wallet is locked: its payouts show again once it is unlocked. Mining and the DNA carry on." }));
      out.push(h("div", { class: "dk-rows" },
        row("Accepted shares (this run)", int(m.accepted_shares)),
        row("Blocks found (this run)", int(m.blocks)),
        mineBlocks !== null ? row("Of the last " + lastData.blocks.length + " blocks, paying you", String(mineBlocks)) : null,
        acct ? row("Your shares in the window (" + (acct.window || "-") + " blocks)", int(acct.recent_shares)) : null));
      return out;
    });
    put($("dkEarn"), [e ? [e.valid, e.periods.day && e.periods.day.expected, e.periods.week && e.periods.week.expected] : null, S.app.devnet], () => {
      if (!e || !e.valid) return [h("p", { class: "dk-note", text: m.hashrate_hs ? "Your DNA does not know the network's hashrate yet." : "Starts once your miner has measured its hashrate." })];
      return [h("div", { class: "dk-earn-2" },
        h("div", null, h("span", { text: "per day" }), amountEl(e.periods.day.expected), h("small", { text: q4(e.periods.day.low) + " to " + q4(e.periods.day.high) + ", 9 times in 10" })),
        h("div", null, h("span", { text: "per week" }), amountEl(e.periods.week.expected), h("small", { text: q4(e.periods.week.low) + " to " + q4(e.periods.week.high) }))),
        h("p", { class: "dk-note", text: "QBQ, at today's difficulty and reward, from your measured hashrate and your DNA's estimate of the network. Not a promise." + (S.app.devnet ? " Devnet coins have no value." : "") })];
    });
  }

  function renderUptime(S) {
    const m = S.miner, d = S.chain.dna;
    put(ui.$("dkUptime"), [Math.floor((m.uptime_secs || 0) / 60), Math.floor((m.mining_secs || 0) / 60), d.uptime_secs === null ? null : Math.floor(d.uptime_secs / 60), m.phase], () => [
      row("Miner running for", m.pid || m.uptime_secs ? duration(m.uptime_secs) : "not running"),
      row("Of that, searching", m.mining_secs ? duration(m.mining_secs) : "-"),
      S.chain.mode === "full" ? row("Your DNA running for", d.uptime_secs === null ? "-" : duration(d.uptime_secs)) : null]);
  }

  function renderData(d) {
    if (!open || !ui) return;
    lastData = d;
    const $ = ui.$;
    if (!d || !d.available) {
      setText($("dkMapCap"), d && d.why ? d.why : "Your DNA is not answering.");
      return;
    }
    // Network hashrate and difficulty.
    const sp = d.stats && Array.isArray(d.stats.points) ? d.stats.points : [];
    ui.net.set([
      { points: sp.map((p) => [p.time * 1000, p.hashrate]) },
      { points: sp.map((p) => [p.time * 1000, p.difficulty]), color: "c2" }], "Your DNA has no statistics for this range yet");
    // Block intervals, oldest on the left.
    const bl = Array.isArray(d.blocks) ? d.blocks.slice().reverse() : [];
    ui.blocks.set(bl.map((b, i) => ({ value: b.interval, mine: b.mine, label: i === 0 || i === bl.length - 1 ? "#" + int(b.height) : "" })), "No blocks yet");
    const last = d.blocks && d.blocks[0];
    setText($("dkBlocksNote"), last ? " \u00b7 last block " + ago(Date.now() / 1000 - last.time) : "");
    // The map.
    const nm = d.netmap;
    ui.map.update(nm);
    const light = ctx.state() && ctx.state().chain.mode === "light";
    setText($("dkMapCap"), nm ? linesCaption(nm, light) || "Your DNA runs without the country table: no country is placed." : "");
    setText($("dkMapSrc"), nm ? (nm.nodes_total ?? 0) + " DNA observed, counted by country, never placed" : "");
    put($("dkCountries"), nm ? [nm.countries, nm.peer_countries] : null, () => (nm ? countryList(h, nm, 6) : []));
    sizeBars($("dkCountries"));
    setText($("dkCredit"), nm && nm.geography === "country" && nm.geography_attribution ? "Countries: " + nm.geography_attribution : "");
    render(ctx.state());
  }

  function renderFeed() {
    if (!ui) return;
    const ev = live.recentEvents().slice(0, 7);
    put(ui.$("dkFeed"), ev.map((x) => [x.kind, x.at, x.height, x.count, Math.floor((Date.now() - x.at) / 10000)]), () => ev.length
      ? ev.map((x) => h("li", { class: x.kind }, h("span", { class: "dk-ev-ic" }, icon(x.kind === "block" ? "box" : "send")),
        h("span", { text: x.kind === "block" ? (x.count > 1 ? x.count + " blocks arrived, up to " + int(x.height) : "Block " + int(x.height) + " arrived") : (x.count === 1 ? "A transaction" : x.count + " transactions") + " entered the mempool" + (x.size ? " (" + bytes(x.size) + ")" : "") }),
        h("small", { text: ago((Date.now() - x.at) / 1000) })))
      : [h("li", { class: "dk-feed-empty", text: "Waiting for the next block or transaction. Nothing is shown that did not happen." })]);
  }

  ctx.onState((S) => {
    // The button exists once there is a chain to show.
    const b = document.getElementById("dashBtn");
    if (b) b.hidden = !S.app.launched;
    if (open) { render(S); renderFeed(); }
  });
  live.onData((d) => { if (open) renderData(d); });
  // At most one height pulse every few seconds: a development network makes a block a second.
  let pulsedAt = 0;
  live.onEvent((ev) => {
    if (!open || !ui) return;
    ui.map.pulse(ev);
    renderFeed();
    if (ev.kind === "block" && !quiet() && Date.now() - pulsedAt > 4000) {
      pulsedAt = Date.now();
      const t = ui.$("dk-height");
      t.classList.remove("pulse"); void t.offsetWidth; t.classList.add("pulse");
    }
  });
  window.addEventListener("resize", () => { if (open) wakeControls(); });

  return { open: show, close: hide, toggle: () => (open ? hide() : show()), isOpen: () => open };
}
