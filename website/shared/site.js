/* Runs on every page of both sites: the menu, the theme hand-over between the two domains,
   the network status in the header, the compact network card and the live heartbeat (live.js)
   that the explorer, the landing pages and /network/ follow.

   Truthful before launch: when the API does not answer, the header says "Pre-launch" (or,
   in a build made after launch, "Data unavailable") and the network card says "Network data
   unavailable". No zero and no invented number is ever shown, and nothing spins for longer
   than one request timeout. */
import { config, get, whyUnavailable, fmtInt, fmtHashrate, fmtDuration, qbq, utc, num } from "./api.js";
import { createHeartbeat, tipOf, diffTip, BASE_MS, SLOW_MS } from "./live.js";
import "./nav.js";
import "./depth.js";

const root = document.documentElement;
const POLL_MS = SLOW_MS;
const LIVE_PAGES = new Set(["home", "explorer", "network"]);
const STALE_AFTER_S = 1800;

/* ---- menu (a <details>, so it also works without script) ---- */
const menu = document.getElementById("menu");
if (menu) {
  document.addEventListener("click", (e) => {
    if (!menu.open) return;
    if (!menu.contains(e.target) || (e.target.closest && e.target.closest(".menu-panel a"))) menu.open = false;
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && menu.open) { menu.open = false; const s = menu.querySelector("summary"); if (s) s.focus(); }
  });
}

/* ---- theme: the button's name follows the state; links to the other site carry the choice ---- */
function chosenTheme() {
  try { const t = window.localStorage.getItem("qbq-theme"); return t === "dark" || t === "light" ? t : null; } catch (e) { return null; }
}
const otherSites = Object.values(config.sites || {}).filter((u) => { try { return new URL(u).origin !== window.location.origin; } catch (e) { return false; } });
document.addEventListener("click", (e) => {
  const a = e.target.closest ? e.target.closest("a[href]") : null;
  if (!a) return;
  const theme = chosenTheme();
  if (!theme) return;
  let url;
  try { url = new URL(a.href); } catch (err) { return; }
  if (!otherSites.some((u) => new URL(u).origin === url.origin)) return;
  url.searchParams.set("theme", theme);
  a.href = url.toString();
}, true);

/* ---- the explorer's search box on the landing pages: "/" puts the cursor in it ---- */
document.addEventListener("keydown", (e) => {
  if (e.key !== "/" || e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented) return;
  const t = e.target;
  if (t && (t.isContentEditable || /^(input|textarea|select)$/i.test(t.tagName || ""))) return;
  const box = document.querySelector("[data-find-input], #exQ");
  if (!box) return;
  e.preventDefault();
  box.focus();
  box.select();
});

/* ---- network status ---- */
const NETWORKS = { mainnet: "Live", testnet: "Testnet", devnet: "Devnet" };

function setText(sel, text, scope = document) { scope.querySelectorAll(sel).forEach((el) => { el.textContent = text; }); }

function paintStatus(kind, text) {
  document.querySelectorAll("[data-net-status]").forEach((pill) => {
    pill.classList.remove("ok", "warn", "info");
    if (kind === "ok") pill.classList.add("ok");
    else if (kind === "stale") pill.classList.add("warn");
    else if (kind === "test") pill.classList.add("info");
    const dot = pill.querySelector(".dot");
    if (dot) dot.classList.toggle("live", kind === "ok" || kind === "test");
  });
  document.querySelectorAll("[data-net-status-text]").forEach(el => {
    const split = text.indexOf(" · ");
    el.textContent = split < 0 ? text : text.slice(0, split);
    if (split >= 0) {
      const height = document.createElement("span");
      height.className = "net-height";
      height.textContent = text.slice(split);
      el.append(height);
    }
  });
}

function paintCards(state, info, note) {
  document.querySelectorAll("[data-net-card]").forEach((card) => {
    card.setAttribute("data-state", state);
    card.querySelectorAll("[data-net]").forEach((el) => {
      el.classList.toggle("skel", state === "loading");
      if (state !== "ok" && state !== "stale") { if (state !== "loading") el.textContent = "\u2014"; return; }
      const k = el.getAttribute("data-net");
      if (k === "dna") return;      // not in /v1/info: home.js fills it from /v1/netmap
      el.textContent =
        k === "height" ? fmtInt(info.height) :
        k === "hashrate" ? fmtHashrate(info.hashrate) :
        k === "block_time" ? (num(info.block_time_avg) > 0 ? fmtDuration(info.block_time_avg) : "\u2014") :
        k === "issued" ? qbq(info.issued, { maxDecimals: 0 }) :
        k === "subsidy" ? qbq(info.subsidy) :
        k === "peers" ? fmtInt(info.peers) :
        k === "mempool" ? (info.mempool && Number.isSafeInteger(info.mempool.count) ? fmtInt(info.mempool.count) : "\u2014") :
        k === "difficulty" ? fmtInt(info.difficulty) : "\u2014";
    });
    const pill = card.querySelector("[data-net-state]");
    if (pill) {
      pill.classList.remove("ok", "warn", "info");
      pill.textContent = note.pill;
      if (note.cls) pill.classList.add(note.cls);
    }
    const line = card.querySelector("[data-net-note]");
    if (line) line.textContent = note.line;
    const empty = card.querySelector("[data-net-empty]");
    if (empty) empty.textContent = note.empty || "";
  });
}

function unavailableNote() {
  return whyUnavailable() === "no_answer"
    ? { pill: "Unavailable", line: "", empty: "The DNA that serves this site did not answer. No figure is shown rather than an old or invented one." }
    : { pill: "Pre-launch", line: "", empty: "The QUBIQOIN Network has not launched, so there is nothing to measure yet." };
}

/* A development or test network answers: the pre-launch band stays (mainnet has not launched)
   and says where the figures on the page come from. */
function paintBand(network) {
  document.querySelectorAll("[data-band-test]").forEach((el) => {
    const test = network === "devnet" || network === "testnet";
    el.hidden = !test;
    el.textContent = "";
    if (!test) return;
    // one sentence on a wide screen, a short one on a phone, where every line of the band pushes the page down
    const long = document.createElement("span"), short = document.createElement("span");
    long.className = "band-long";
    short.className = "band-short";
    long.textContent = "The figures on this page come from a " + (network === "devnet" ? "development network (devnet)" : "test network (testnet)") +
      ": test coins without value, not mainnet.";
    short.textContent = (network === "devnet" ? "Devnet" : "Testnet") + " data: test coins without value.";
    el.append(long, short);
  });
}

let last = null;
export function lastInfo() { return last; }

function paint(r) {
  if (r.state !== "ok" || !Number.isSafeInteger(r.data.height)) {
    last = null;
    root.classList.remove("is-live", "has-data");
    root.removeAttribute("data-network");
    paintBand(null);
    paintStatus("off", whyUnavailable() === "no_answer" ? "Data unavailable" : "Pre-launch");
    paintCards("unavailable", null, unavailableNote());
    window.dispatchEvent(new CustomEvent("qbq-info", { detail: null }));
    return;
  }
  const info = r.data;
  last = info;
  // "launched" text is for mainnet only; any other network fills the widgets and keeps the pre-launch statements
  root.classList.add("has-data");
  root.classList.toggle("is-live", info.network === "mainnet");
  root.setAttribute("data-network", NETWORKS[info.network] ? info.network : "unknown");
  paintBand(info.network);
  const label = NETWORKS[info.network] || "Unknown network";
  const age = num(info.median_time) > 0 ? Date.now() / 1000 - info.median_time : null;
  const stale = info.synced === false || (age !== null && age > STALE_AFTER_S);
  const main = info.network === "mainnet";
  if (stale) {
    paintStatus("stale", "Stale \u00b7 block " + fmtInt(info.height));
    paintCards("stale", info, { pill: "Stale", cls: "warn",
      line: "This DNA is behind or has seen no recent block. Median time of its tip: " + utc(info.median_time) + "." });
  } else {
    paintStatus(main ? "ok" : "test", label + " \u00b7 block " + fmtInt(info.height));
    paintCards("ok", info, { pill: label, cls: main ? "ok" : "info",
      line: (main ? "" : label + " data, not mainnet. ") + "As reported by the DNA that serves this site. Updated " + utc(Date.now() / 1000) + "." });
  }
  window.dispatchEvent(new CustomEvent("qbq-info", { detail: info }));
}

/* ---- the heartbeat (live.js): the tip every 15 s on the pages that follow it, every 30 s elsewhere ----
   Each answer repaints the status above, and a change of the tip goes to the page as a "qbq-live"
   event ({ info, tip, change }), from which the explorer, the landing pages and /network/ fetch
   again only what changed. The indicators [data-live-ind] say whether the page is following. */
const page = document.body ? document.body.getAttribute("data-page") : "";
const BEAT_MS = LIVE_PAGES.has(page) ? BASE_MS : POLL_MS;
let tip = null;

const LIVE_TEXT = { live: "Live", retrying: "Reconnecting", offline: "Offline", paused: "Paused", idle: "Connecting" };
function paintLive(s) {
  const every = Math.round(BEAT_MS / 1000) + " seconds";
  const title = s.state === "live" ? "Live: this page asks the DNA for the chain tip every " + every + " and updates what changed."
    : s.state === "paused" ? "Paused while this tab is hidden. It catches up as soon as you come back."
    : (whyUnavailable() === "prelaunch" ? "Pre-launch: no DNA answers yet." : "The DNA did not answer.") + " Next try in " + fmtDuration((s.delay || BEAT_MS) / 1000) + "; nothing is shown that it did not send.";
  // before launch a silent API is the expected state, not a lost connection
  const pre = (s.state === "retrying" || s.state === "offline") && whyUnavailable() === "prelaunch";
  document.querySelectorAll("[data-live-ind]").forEach((el) => {
    el.hidden = false;
    el.setAttribute("data-state", pre ? "prelaunch" : s.state);
    el.title = title;
    const text = el.querySelector("[data-live-text]");
    if (text) text.textContent = pre ? "Pre-launch" : LIVE_TEXT[s.state] || "Live";
    const dot = el.querySelector(".dot");
    if (dot) dot.classList.toggle("live", s.state === "live");
  });
}

let first = true;
const beat = createHeartbeat({
  base: BEAT_MS,
  fetch: () => {
    if (first) paintCards("loading", null, { pill: "Checking", line: "" });
    first = false;
    return get("/v1/info", { maxAge: 5000 });
  },
  ok: (r) => r.state === "ok" && Number.isSafeInteger(r.data.height),
  isHidden: () => document.hidden,
  onResult: (r, good) => {
    paint(r);
    if (!good) return;
    const next = tipOf(r.data);
    const change = diffTip(tip, next);
    tip = next;
    window.dispatchEvent(new CustomEvent("qbq-live", { detail: { info: r.data, tip: next, change } }));
  },
  onState: paintLive,
});
export function lastTip() { return tip; }
/* For a "try again" button: ask now. */
export function pokeLive() { beat.poke(); }
beat.start();
document.addEventListener("visibilitychange", () => beat.wake());
window.addEventListener("online", () => beat.poke());
