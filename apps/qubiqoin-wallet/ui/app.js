/* QUBIQOIN Wallet: the page.

   Structure follows the upstream wallet's page: one `api()` helper, a state that is polled
   from the local server, tabs in a left rail, in-app dialogs, a command panel on Ctrl+K.
   Differences that matter:

     * Nothing is ever written into the document as markup. Every piece of text, wherever it
       came from (the chain, a peer, the node), goes in as a text node through `h()`.
     * No inline script, style or handler: the page runs under a Content-Security-Policy that
       allows this origin only.
     * English only.

   The session token arrives in the URL fragment, is taken out of the address at once and is
   sent as a header with every request. Passwords and recovery phrases are sent in request
   bodies only, and are never stored by the page. */

import { buildViews } from "/ui/views.js";
import { drawQr } from "/ui/qr.js";
import { emblem, placeCoin } from "/ui/coin.js";
import { walletsUi } from "/ui/wallets.js";
import { initLive } from "/ui/live.js";
import { initDash } from "/ui/dash.js";
import { sounds, tone } from "/ui/audio.js";
import { studioTabs } from "/ui/studio.js";

// ------------------------------------------------------------------ token

const TOKEN_KEY = "qbq-wallet-session";
let token = "";
let pairing = "", paired = false;
try {
  token = location.hash.slice(1) || sessionStorage.getItem(TOKEN_KEY) || "";
  if (location.pathname === "/chrome" && /^pair-[0-9a-f]{32}$/.test(token)) {
    pairing = token.slice(5); token = "";
    sessionStorage.removeItem(TOKEN_KEY);
  }
  paired = location.pathname === "/chrome" || (!location.hash && sessionStorage.getItem("chrome-paired") === "1");
  if (paired && !pairing && (location.hash || sessionStorage.getItem("chrome-paired") !== "1")) token = "";
  if (!paired) sessionStorage.removeItem("chrome-paired");
  document.documentElement.classList.toggle("companion", paired);
  if (token) sessionStorage.setItem(TOKEN_KEY, token);
  // The token leaves the address bar and the history at once.
  history.replaceState(null, "", location.pathname);
} catch (e) { token = location.hash.slice(1); }

// ------------------------------------------------------------------ small helpers

const $ = (id) => document.getElementById(id);
const SVG_NS = "http://www.w3.org/2000/svg";

/* Builds an element. Children that are strings become text nodes: nothing given to this
   function is ever parsed as markup. */
export function h(tag, props, ...kids) {
  const el = document.createElement(tag);
  if (props) {
    for (const [k, v] of Object.entries(props)) {
      if (v === undefined || v === null || v === false) continue;
      if (k === "class") el.className = v;
      else if (k === "text") el.textContent = String(v);
      else if (k === "on") for (const [ev, fn] of Object.entries(v)) el.addEventListener(ev, fn);
      else if (k === "data") for (const [dk, dv] of Object.entries(v)) el.dataset[dk] = dv;
      else if (k === "hidden" || k === "disabled" || k === "checked" || k === "open" || k === "readOnly") el[k] = !!v;
      else if (k === "value") el.value = v;
      else el.setAttribute(k, v === true ? "" : String(v));
    }
  }
  append(el, kids);
  return el;
}
function append(el, kids) {
  for (const kid of kids) {
    if (kid === undefined || kid === null || kid === false) continue;
    if (Array.isArray(kid)) append(el, kid);
    else if (kid instanceof Node) el.appendChild(kid);
    else el.appendChild(document.createTextNode(String(kid)));
  }
}
export function icon(name, cls) {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("class", "ic" + (cls ? " " + cls : ""));
  svg.setAttribute("aria-hidden", "true");
  const use = document.createElementNS(SVG_NS, "use");
  use.setAttribute("href", "#i-" + name);
  svg.appendChild(use);
  return svg;
}
export function svgEl(tag, attrs) {
  const el = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs || {})) el.setAttribute(k, String(v));
  return el;
}
/* Replaces the children of `el` only when `data` changed since the last call: fields a person
   is typing into are never rebuilt under their hands. */
export function put(el, data, render) {
  const key = JSON.stringify(data === undefined ? null : data);
  if (el._memo === key) return;
  el._memo = key;
  const out = render(data);
  el.replaceChildren(...(Array.isArray(out) ? out.flat(Infinity).filter((x) => x !== null && x !== undefined && x !== false).map((x) => (x instanceof Node ? x : document.createTextNode(String(x)))) : [out]));
}
export function setText(el, text) { const t = String(text ?? ""); if (el.textContent !== t) el.textContent = t; }

// ------------------------------------------------------------------ numbers

const QUBIT = 100000000;
/* 123450000000 -> "1,234.50": thousands separated, at least two decimals, at most eight.
   Integer arithmetic only (every amount is below 2^53). */
export function qbq(q) {
  const n = Math.trunc(Number(q) || 0), neg = n < 0, a = Math.abs(n);
  const whole = Math.floor(a / QUBIT), frac = a % QUBIT;
  const w = String(whole).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  let f = String(frac).padStart(8, "0").replace(/0+$/, "");
  while (f.length < 2) f += "0";
  return (neg ? "-" : "") + w + "." + f;
}
export const int = (n) => (n === null || n === undefined ? "-" : String(Math.trunc(Number(n))).replace(/\B(?=(\d{3})+(?!\d))/g, ","));
export function hashrate(hs) {
  if (!(hs > 0)) return "0 H/s";
  const units = ["H/s", "kH/s", "MH/s", "GH/s", "TH/s"];
  let v = hs, i = 0;
  while (v >= 1000 && i < units.length - 1) { v /= 1000; i++; }
  return (v >= 100 || i === 0 ? v.toFixed(0) : v >= 10 ? v.toFixed(1) : v.toFixed(2)) + " " + units[i];
}
export function bytes(n) {
  if (n === null || n === undefined) return "-";
  const units = ["bytes", "kB", "MB", "GB", "TB"];
  let v = Number(n), i = 0;
  while (v >= 1024 && i < units.length - 1) { v /= 1024; i++; }
  return (i === 0 ? String(v) : v.toFixed(v >= 100 ? 0 : 1)) + " " + units[i];
}
export function duration(secs) {
  const s = Math.max(0, Math.round(Number(secs) || 0));
  if (s < 60) return s + " s";
  if (s < 3600) return Math.floor(s / 60) + " min " + (s % 60 ? (s % 60) + " s" : "");
  if (s < 86400) return Math.floor(s / 3600) + " h " + Math.floor((s % 3600) / 60) + " min";
  return Math.floor(s / 86400) + " d " + Math.floor((s % 86400) / 3600) + " h";
}
export function when(unix) {
  if (!unix) return "";
  const d = new Date(unix * 1000), p = (x) => String(x).padStart(2, "0");
  return d.getFullYear() + "-" + p(d.getMonth() + 1) + "-" + p(d.getDate()) + " " + p(d.getHours()) + ":" + p(d.getMinutes());
}

// ------------------------------------------------------------------ api

export async function api(path, body) {
  const headers = { "x-qbq-token": token };
  if (body !== undefined) headers["content-type"] = "application/json";
  let r, j = {};
  // A request that does something (POST) shows the refresh indicator while it runs.
  if (body !== undefined) setBusy(1);
  try {
    try {
      r = await fetch(path, { method: body !== undefined ? "POST" : "GET", headers, body: body !== undefined ? JSON.stringify(body) : undefined, cache: "no-store", credentials: "omit", redirect: "error" });
    } catch (e) {
      const err = new Error("The wallet's own server does not answer. If the wallet was closed, start it again.");
      err.offline = true;
      throw err;
    }
    try { j = await r.json(); } catch (e) { j = {}; }
  } finally {
    if (body !== undefined) setBusy(-1);
  }
  if (!r.ok) {
    const err = new Error(typeof j.error === "string" && j.error ? j.error : "The request failed (" + r.status + ").");
    err.status = r.status; err.data = j;
    throw err;
  }
  return j;
}

// ------------------------------------------------------------------ toast, modal

let toastTimer = 0;
export function toast(message, bad) {
  const t = $("toast");
  t.className = "toast pop " + (bad ? "bad" : "ok");
  t.replaceChildren(icon(bad ? "alert" : "check"), h("span", { text: message }));
  t.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { t.hidden = true; }, bad ? 9000 : 4500);
}
export const fail = (e) => toast(e && e.message ? e.message : String(e), true);

let modalClosed = null;
/* An in-app dialog. `body` is a node or a list of nodes; `actions` are buttons. Returns a
   function that closes it. */
export function openModal({ title, body, actions, wide, onClose, locked }) {
  closeModal();
  setText($("modalTitle"), title);
  $("modalBody").replaceChildren(...[].concat(body).filter(Boolean));
  $("modalActs").replaceChildren(...(actions || []));
  $("modalCard").classList.toggle("wide", !!wide);
  $("modalClose").hidden = !!locked;
  $("modal").hidden = false;
  $("modal").dataset.locked = locked ? "1" : "";
  modalClosed = onClose || null;
  const first = $("modalBody").querySelector("input, select, textarea") || $("modalActs").querySelector(".btn-primary") || $("modalClose");
  if (first) setTimeout(() => first.focus(), 30);
  return closeModal;
}
export function closeModal() {
  if ($("modal").hidden) return;
  $("modal").hidden = true;
  $("modalBody").replaceChildren();
  $("modalActs").replaceChildren();
  const fn = modalClosed; modalClosed = null;
  if (fn) fn();
}
$("modalClose").addEventListener("click", closeModal);
$("modalBackdrop").addEventListener("click", () => { if (!$("modal").dataset.locked) closeModal(); });
export function button(label, opts = {}) {
  const b = h("button", { class: "btn " + (opts.kind || "") + (opts.small ? " btn-sm" : ""), type: "button", title: opts.title, disabled: opts.disabled, id: opts.id },
    opts.icon ? icon(opts.icon) : null, h("span", { text: label }));
  if (opts.on) b.addEventListener("click", async () => {
    if (b.disabled) return;
    b.disabled = true;
    try { await opts.on(b); } catch (e) { fail(e); }
    if (b.isConnected) b.disabled = false;
  });
  return b;
}
export function confirmModal({ title, text, ok, danger, body }) {
  return new Promise((resolve) => {
    let done = false;
    const finish = (v) => { if (done) return; done = true; closeModal(); resolve(v); };
    openModal({
      title,
      body: [text ? h("p", { class: "muted", text }) : null].concat(body || []),
      actions: [button("Cancel", { on: () => finish(false) }), button(ok || "OK", { kind: danger ? "btn-danger" : "btn-primary", on: () => finish(true) })],
      onClose: () => { if (!done) { done = true; resolve(false); } },
    });
  });
}
export function field(label, input, hint) {
  const id = input.id || "f" + Math.random().toString(36).slice(2, 9);
  input.id = id;
  return h("div", { class: "field" }, h("label", { for: id, text: label }), input, hint ? h("div", { class: "field-hint", text: hint }) : null);
}
export function notice(tone, title, text, extra) {
  return h("div", { class: "notice " + (tone || "") , role: tone === "bad" ? "alert" : null },
    icon(tone === "ok" ? "check" : tone === "bad" || tone === "warn" ? "alert" : "info"),
    h("div", null, title ? h("b", { text: title }) : null, text ? h("p", { text }) : null, extra || null));
}
export function pill(tone, text, ic) {
  return h("span", { class: "pill " + (tone || "") }, icon(ic || (tone === "ok" ? "check" : tone === "bad" || tone === "warn" ? "alert" : "info")), h("span", { text }));
}
export function hashbox(text, label) {
  const span = h("span", { class: "hash", text });
  const btn = h("button", { class: "btn btn-sm", type: "button", title: "Copy" }, icon("copy"), h("span", { text: label || "Copy" }));
  btn.addEventListener("click", () => copyChecked(text, btn));
  return h("div", { class: "hashbox" }, span, btn);
}
/* Copies, then reads the clipboard back and says whether it holds exactly that text. */
export async function copyChecked(text, btn) {
  const label = btn ? btn.querySelector("span") : null;
  const before = label ? label.textContent : "";
  try {
    await navigator.clipboard.writeText(text);
  } catch (e) {
    const area = h("textarea", { class: "sr-only", readOnly: true });
    area.value = text; document.body.appendChild(area); area.select();
    let done = false;
    try { done = document.execCommand("copy"); } catch (e2) { done = false; }
    area.remove();
    if (!done) { toast("Copying was refused. Select the text and copy it by hand.", true); return false; }
  }
  let verified = false;
  try { verified = (await navigator.clipboard.readText()) === text; } catch (e) { verified = false; }
  if (label) { label.textContent = verified ? "Copied and checked" : "Copied"; btn.dataset.copied = "true"; setTimeout(() => { label.textContent = before; delete btn.dataset.copied; }, 2200); }
  toast(verified ? "Copied. The clipboard holds exactly this text." : "Copied.");
  return true;
}

// ------------------------------------------------------------------ state

export let S = null;
let offline = false, pollTimer = 0, lastGood = 0, sessionEnded = false;
const listeners = [];

async function refresh() {
  try {
    const old = S;
    S = await api("/api/state");
    sounds(S.settings.sounds);
    if (!old) tone("open");
    if (old?.unlocked && !S.unlocked) {
      tone("close");
      if (!$("modal").hidden && !$("modal").dataset.locked) closeModal();
    }
    if (paired && S.signing?.outcome?.result === "sent" && old && old.signing?.outcome?.txid !== S.signing.outcome.txid) tone("sent");
    offline = false; lastGood = Date.now();
  } catch (e) {
    if (e.status === 401 || e.status === 403 || (paired && e.offline)) {
      if (paired) {
        token = ""; sessionStorage.removeItem(TOKEN_KEY);
        closeModal(); $("views").replaceChildren(); S = null;
      }
      showFatal(paired ? "This read-only session has ended. Pair again from the desktop wallet." : "This window is not the wallet's own window. Close it and start QBQ Wallet again."); return;
    }
    offline = true;
  }
  try { render(); } catch (e) { console.error(e); }
  if (S) for (const f of listeners) { try { f(S); } catch (e) { console.error(e); } }
  // After render: renderTop sets the pill's classes afresh.
  showRefresh();
}
function schedule() {
  clearTimeout(pollTimer);
  if (sessionEnded) return;
  const fast = S && S.signing && S.signing.active;
  pollTimer = setTimeout(async () => { await refresh(); schedule(); }, fast ? 350 : 1500);
}
export async function refreshNow() {
  setBusy(1);
  try { await refresh(); } finally { setBusy(-1); }
  schedule();
}

function showFatal(text) {
  sessionEnded = true;
  updateHeaderStats(false);
  views?.console?.reset?.();
  clearTimeout(pollTimer);
  $("splash").hidden = false;
  $("splash").classList.remove("is-leaving");
  $("splash").dataset.state = "error";
  $("splashStages").replaceChildren();
  window.QbqLoader.set({ status: text, progress: null });
  $("shell").hidden = true;
}

// ------------------------------------------------------------------ refresh indicator

/* After start-up, data that is being refreshed never brings the start-up screen back. Two
   light signs instead (app.css, "Refresh indicator"): a hairline under the top bar while a
   request the person started runs or the server does not answer, and a small orbit in the
   sync pill while the DNA starts again or catches up. */
let busy = 0;
function setBusy(delta) { busy = Math.max(0, busy + delta); showRefresh(); }
function showRefresh() {
  const open = splashDone && !$("shell").hidden;
  const c = S && S.chain;
  const catching = open && !!c && S.app.launched && (c.stage === "starting" || c.stage === "checking" || c.stage === "verifying");
  const on = open && (busy > 0 || offline);
  $("refreshBar").classList.toggle("on", on);
  $("stage").setAttribute("aria-busy", on || catching ? "true" : "false");
  $("syncPill").classList.toggle("refreshing", catching);
}

// A person did something: the automatic lock starts counting again.
let lastPing = 0;
function activity() {
  if (paired) return;
  const now = Date.now();
  if (!S || !S.unlocked || now - lastPing < 20000) return;
  lastPing = now;
  fetch("/api/activity", { method: "POST", headers: { "x-qbq-token": token, "x-qbq-input": "1", "content-type": "application/json" }, body: "{}" }).catch(() => {});
}
for (const ev of ["pointerdown", "keydown", "wheel"]) document.addEventListener(ev, activity, { passive: true, capture: true });

// ------------------------------------------------------------------ splash

const STAGES = [["starting", "Starting the DNA"], ["checking", "Checking the network"], ["verifying", "Verifying headers"], ["ready", "Ready"]];
let splashDone = false;
const splashSince = Date.now();
function renderSplash() {
  if (splashDone) return;
  const loader = window.QbqLoader, splash = $("splash");
  // A first start that takes a while says why, once, calmly.
  $("splashHint").hidden = Date.now() - splashSince < 12000;
  if (!S) { loader.set({ status: offline ? "Waiting for the wallet's server" : "Starting the wallet", progress: null }); return; }
  const c = S.chain;
  // A remote node can be slow or offline. Keep the connection picker accessible.
  const nothingToWait = !S.app.launched || S.settings.dna_setup_pending || c.stage === "off" || (c.mode === "light" && c.stage === "checking");
  const order = STAGES.map((s) => s[0]);
  const at = c.stage === "failed" ? -1 : order.indexOf(c.stage);
  const list = $("splashStages");
  if (nothingToWait) list.replaceChildren();
  else put(list, [c.stage, c.mode], () => STAGES.map(([key, label], i) => {
    const text = key === "starting" && c.mode === "light" ? "Connecting to the Light DNA node" : label;
    return h("li", { class: c.stage === "failed" && i === 0 ? "bad" : at > i || c.stage === "ready" ? "done" : at === i ? "now" : "", text });
  }));
  loader.set({ status: c.stage === "failed" ? (c.error || "The DNA is not running") : c.stage_text, progress: c.stage === "verifying" && c.progress !== null ? c.progress : null });
  // The splash covers starting and checking. It leaves when the node is ready, when real
  // verification progress is known (the page then shows it), or when something failed
  // (the page then says what).
  if (nothingToWait || c.stage === "ready" || c.stage === "failed" || (c.stage === "verifying" && c.progress !== null)) {
    splashDone = true;
    $("shell").hidden = false;
    if (c.stage === "ready" || nothingToWait) loader.done(nothingToWait ? "" : "Ready");
    else { splash.classList.add("is-leaving"); setTimeout(() => { splash.hidden = true; }, 240); }
  }
}

// ------------------------------------------------------------------ tabs

const TABS = [
  { group: "Wallet" },
  { id: "overview", label: "Overview", icon: "overview", title: "Overview", sub: "" },
  { id: "send", label: "Send", icon: "send", title: "Send", sub: "Review the amount and fee before signing." },
  { id: "receive", label: "Receive", icon: "receive", title: "Receive", sub: "A fresh address for every payment, with its QR code." },
  { id: "history", label: "History", icon: "history", title: "History", sub: "Payments and mining payouts." },
  { id: "qid", label: "Q-ID", icon: "qid", title: "Q-ID names", sub: "A readable name such as alice.q that resolves to an address." },
  {id:"bitcoin",label:"Bitcoin",title:"Bitcoin",icon:"btc",sub:"Receive, check your balance and review payments."},
  ...studioTabs.payments,
  { id: "split", label: "Split payment", icon: "qsplit", title: "Split payment", sub: "Pay several recipients in one transaction." },
  { group: "Contracts" },
  {id:"recovery",label:"Deposit recovery",title:"Deposit recovery",icon:"refund",sub:"Check previous time-locked deposits and automatic returns."},
  { id: "vault", label: "Vault", icon: "qvault", title: "Vault", sub: "Set a threshold for multiple signers and review spending conditions." },
  { id: "inheritance", label: "Inheritance", icon: "qinheritance", title: "Inheritance", sub: "Plan access for a beneficiary after a deadline." },
  { id: "escrow", label: "Escrow", icon: "qescrow", title: "Escrow", sub: "Agree on buyer, seller and arbitrator keys." },
  { group: "Network" },
  ...studioTabs.network,
  { id: "mining", label: "Mining", icon: "mining", title: "Mining", sub: "Manage your CPU and GPU miners." },
  { id: "dna", label: "DNA", icon: "dna", title: "Your DNA", sub: "The node this wallet verifies the chain with." },
  ...studioTabs.tools,
  { group: "Application" },
  { id: "security", label: "Security", icon: "security", title: "Security center", sub: "Check backups, access and verification." },
  { id: "settings", label: "Settings", icon: "settings", title: "Settings", sub: "Appearance, network, updates and behaviour." },
  { id: "about", label: "About", icon: "about", title: "About", sub: "Version, origin and licences." },
];
let tab = "overview";
try { const t = sessionStorage.getItem("qbq-tab"); if (TABS.some((x) => x.id === t)) tab = t; } catch (e) { /* first run */ }
let views = null;

// Shortcuts focus the section, never a control which could expose a secret.
const shortcuts = [
  { tab:"receive", anchor:"recvList", icon:"book", label:"My addresses" },
  { tab:"security", anchor:"revealBtn", icon:"key", label:"Recovery backup" },
  { tab:"settings", anchor:"lockSel", icon:"lock", label:"Automatic lock" },
  { tab:"settings", anchor:"soundSwitch", icon:"theme", label:"Theme & sounds" },
  { tab:"settings", anchor:"autoUpdNote", icon:"refresh", label:"Updates" },
];
function openShortcut(item) {
  if (paired || !S?.unlocked) return;
  go(item.tab);
  const card = $(item.anchor)?.closest(".card");
  if (!card) return;
  card.tabIndex = -1;
  card.focus({preventScroll:true});
  card.scrollIntoView({block:"nearest", behavior:"instant"});
}
function availableTab(t) {
  return !!t && (t.id !== "recovery" || (!paired && S?.app?.devnet === false));
}
function buildRail() {
  const rail = $("rail");
  rail.replaceChildren();
  let section;
  function item(label, glyph, data, click) {
    return h("button", {class:"rail-btn", type:"button", data, on:{click}},
      h("span", {class:"rail-ic"}, icon(glyph)), h("span", {text:label}));
  }
  for (const t of TABS.filter(availableTab)) {
    if (t.group) {
      const toggle = h("button", {class:"rail-group", type:"button", "aria-expanded":"true"},
        h("span", {text:t.group}), icon("chevron"));
      toggle.onclick = () => toggle.setAttribute("aria-expanded", String(toggle.getAttribute("aria-expanded") !== "true"));
      section = h("div", {class:"rail-section", data:{section:t.group}}, toggle);
      rail.append(section);
      continue;
    }
    section.append(item(t.label, t.icon, {tab:t.id}, () => go(t.id)));
  }
  // Keep browser actions out of TABS. They must never replace the current
  // wallet view or become a saved startup tab.
  section.append(item("News", "list", {external:"news"}, () => openLink("news")));
  rail.append(h("div", {class:"rail-foot"}, icon("lock"), h("span", {text:paired ? "Read-only access" : "Local signing"})));
}
export function go(id) {
  const target = TABS.find(t => t.id === id);
  if (!target) return;
  if (!availableTab(target)) id = "overview";
  tab = id;
  try { sessionStorage.setItem("qbq-tab", id); } catch (e) { /* private mode */ }
  showTab();
  if (innerWidth <= 860) $("rail").querySelector('[aria-current="page"]')?.scrollIntoView({block:"nearest",inline:"center"});
  $("page").scrollTop = 0;
}
function showTab() {
  if (!availableTab(TABS.find(x => x.id === tab))) tab = "overview";
  const t = TABS.find((x) => x.id === tab);
  setText($("pgTitle"), t.title); setText($("pgSub"), t.sub);
  $("pgSub").hidden = !t.sub;
  for (const b of $("rail").querySelectorAll(".rail-btn")) {
    if (b.dataset.tab === tab) {
      b.setAttribute("aria-current", "page");
      b.parentElement.querySelector(".rail-group").setAttribute("aria-expanded", "true");
    } else b.removeAttribute("aria-current");
  }
  for (const v of Object.values(views)) v.root.hidden = v.id !== tab;
  wallets.badge($("pgWallet"), S, tab);
  const v = views[tab];
  if (v) { if (v.shown) v.shown(S); if (S) v.update(S); }
  placeCoin();
}

// ------------------------------------------------------------------ top bar and banners

// The native server binds a fresh local port on every launch. Persist
// explicit changes through its authenticated settings endpoint as well as
// the page's theme switch. A browser companion only changes its own tab.
let themeWrite = Promise.resolve();
window.addEventListener("qbq-theme", ({detail}) => {
  if (paired || !S || (detail !== "dark" && detail !== "light")) return;
  themeWrite = themeWrite.then(() => api("/api/settings", { light_theme: detail === "light" })).catch(fail);
});

// This strip consumes the existing node snapshot and any Bitcoin balance
// already requested by the active wallet. It never queries a provider.
let headerBitcoin = null, headerHidden = null;
function updateHeaderStats(show) {
  const stats = $("headerStats"), funds = $("headerFunds"), balance = $("headerBalance");
  if (!show || !S?.unlocked || !S.wallet || offline || sessionEnded) {
    stats.hidden = true;
    put(balance, null, () => []);
    setText($("headerHashrate"), "");
    headerBitcoin = null;
    return;
  }
  if (headerBitcoin?.wallet !== S.active || Date.now() - headerBitcoin?.at > 45000) headerBitcoin = null;
  const hidden = headerHidden ?? S.settings.hide_header_balance;
  const qb = S.wallet.balance, available = qb.spendable ?? qb.available;
  const text = hidden ? "•••• QBQ" : Number.isSafeInteger(available) ? qbq(available) + " QBQ" : "— QBQ";
  const btc = !hidden && headerBitcoin ? qbq(headerBitcoin.sats) + " BTC" : "";
  // Never put masked values into accessible labels, tooltips or attributes.
  const action = hidden ? "Show header balance" : "Hide header balance";
  funds.setAttribute("aria-label", action);
  funds.title = action + " · Active wallet, available to spend";
  funds.classList.toggle("masked", !!hidden);
  put(balance, [text, btc], () => [h("b", {text}), btc ? h("span", {text:btc}) : null]);
  const rate = S.chain.hashrate;
  const current = S.chain.stage === "ready" && S.chain.reachable && Number.isFinite(rate) && rate >= 0;
  setText($("headerHashrate"), current ? hashrate(rate) : "— H/s");
  $("headerHash").title = current ? "Estimated network hashrate · Open node details" : "No current network estimate · Open node details";
  stats.hidden = false;
}
window.addEventListener("wallet-bitcoin-balance", ({detail}) => {
  if (!S?.unlocked || S.active !== detail?.wallet || !S.wallet) return;
  headerBitcoin = Number.isSafeInteger(detail.sats) && detail.sats >= 0
    ? {wallet: S.active, sats: detail.sats, at: Date.now()} : null;
  if (!$("headerStats").hidden) updateHeaderStats(true);
});
$("headerHash").addEventListener("click", () => { if (S?.unlocked) go("dna"); });
$("headerFunds").addEventListener("click", async () => {
  if (!S?.unlocked || $("headerFunds").disabled) return;
  const hide = !(headerHidden ?? S.settings.hide_header_balance);
  headerHidden = hide;
  updateHeaderStats(true);
  if (paired) return;
  $("headerFunds").disabled = true;
  try {
    await api("/api/settings", {hide_header_balance:hide});
    await refreshNow();
    if (S.settings.hide_header_balance === hide) headerHidden = null;
  } catch {
    toast("The header preference applies to this session only.");
  } finally { $("headerFunds").disabled = false; }
});

function renderTop() {
  setText($("walletVersion"), S.app.version);
  const a = S.app;
  const tag = $("netTag");
  // The full words where there is room, one word in a narrow window (app.css).
  const long = a.devnet ? "Devnet: test coins, no value" : a.launched ? a.network_name : "Mainnet: not launched";
  const short = a.devnet ? "Devnet" : a.launched ? a.network_name : "Not launched";
  put(tag, [long, short], () => [h("span", { class: "long", text: long }), h("span", { class: "short", text: short })]);
  tag.title = long;
  tag.className = "tag net-tag" + (a.devnet ? " devnet" : "");
  wallets.chip(S);
  $("lockBtn").hidden = paired || !S.unlocked;
  $("cmdBtn").hidden = !S.unlocked;
  const pillEl = $("syncPill"), c = S.chain;
  pillEl.hidden = !a.launched || S.settings.dna_setup_pending;
  const tone = c.stage === "ready" ? "ok" : c.stage === "failed" ? "bad" : "warn";
  pillEl.className = "pill sync-pill " + tone;
  setText($("syncText"), c.stage === "ready" ? (c.mode === "full" ? "Full DNA" : "Light DNA") + " verified to block " + int(c.height) : c.stage_text);
}

function renderBanners() {
  const list = [];
  if (S.app.fixture) list.push({ tone: "fixture", icon: "alert", text: "SCREENSHOT FIXTURE MODE. Wherever a recovery phrase would be shown, sample words are shown instead. Do not use this mode for a real wallet." });
  if (offline) list.push({ tone: "bad", icon: "alert", text: "The wallet's own server does not answer. What you see is from " + Math.round((Date.now() - lastGood) / 1000) + " s ago." });
  const scr = S.update.screen;
  if (scr.banner) list.push({ tone: scr.tone === "bad" ? "bad" : "warn", icon: "alert", text: scr.banner, action: scr.install || !scr.release_page ? ["Open Settings", () => go("settings")] : ["Open the release page", () => openLink("release")] });
  if (!paired && !S.app.devnet && S.app.launched && !S.unlocked && !S.settings.dna_setup_pending && !changeDna) {
    const c = S.chain;
    if (c.stage === "failed" || c.stage === "off") {
      list.push({ tone: "warn", icon: "alert", text: c.stage_text + ". " + (c.error || "Check your connection."), action: ["Change connection", openDnaSetup] });
    }
  }
  if (S.app.launched && S.unlocked) {
    const c = S.chain;
    if (c.stage === "failed") list.push({ tone: "bad", icon: "alert", text: (c.mode === "full" ? "Your DNA is not running. " : "The Light DNA node does not answer. ") + (c.error || "") + " Balances are from the last verified block.", action: ["Open the DNA tab", () => go("dna")] });
    else if (c.stage === "verifying") list.push({ tone: "info", icon: "info", text: c.verification.title + ". " + c.stage_text + "." });
    else if (c.stage === "off" && c.mode === "light") list.push({ tone: "warn", icon: "alert", text: "Light DNA has no node to read from, so nothing is being verified.", action: ["Open the DNA tab", () => go("dna")] });
    if (S.sync_error) list.push({ tone: "warn", icon: "alert", text: "The wallet could not bring itself up to date: " + S.sync_error });
    if (S.wallet && !S.wallet.backup_confirmed && !backupTokens) list.push({ tone: "warn", icon: "key", text: "The backup of this wallet's recovery phrase has not been confirmed. Without the phrase, a lost computer means lost coins.", action: ["Confirm the backup", () => startBackupCheck()] });
    if (c.low_disk && c.mode === "full") list.push({ tone: "warn", icon: "alert", text: "Less than 5 GB is free on the disk that holds the chain. Light DNA needs almost no space and keeps verifying headers and proofs.", action: ["Open the DNA tab", () => go("dna")] });
  }
  put($("banners"), list.map((b) => [b.tone, b.text, b.action ? b.action[0] : ""]), () => list.map((b) =>
    h("div", { class: "banner " + b.tone, role: b.tone === "bad" ? "alert" : "status" }, icon(b.icon), h("p", { text: b.text }),
      b.action ? h("button", { class: "btn btn-sm", type: "button", text: b.action[0], on: { click: b.action[1] } }) : null)));
}

export async function openLink(target, id) {
  if (paired) {
    const url = S?.links?.[target];
    if (typeof url === "string") window.open(url, "_blank", "noopener,noreferrer");
    else toast("Open this link from the desktop wallet.");
    return;
  }
  try { await api("/api/open", { target, id: id || "" }); } catch (e) { fail(e); }
}

// ------------------------------------------------------------------ stage: which screen

let adding = false;      // the owner asked to add another wallet
let changeDna = false;
let backupTokens = null; // the words of a wallet that was just created (kept in memory only)
let backupStep = "words";

function render() {
  renderSplash();
  if (!S) return;
  renderTop();
  renderBanners();
  const launched = S.app.launched;
  const has = S.wallets.length > 0;
  let screen;
  if (!launched) screen = "prelaunch";
  else if (S.settings.dna_setup_pending || changeDna) screen = "dnaSetup";
  else if (backupTokens) screen = "backup";
  else if (!has || adding) screen = "onboard";
  else if (!S.unlocked) screen = "unlock";
  else screen = "app";
  updateHeaderStats(screen === "app");
  for (const id of ["prelaunch", "dnaSetup", "onboard", "backup", "unlock", "app"]) $(id).hidden = id !== screen;
  if (screen === "prelaunch") renderPrelaunch();
  else if (screen === "dnaSetup") renderDnaSetup();
  else if (screen === "onboard") renderOnboard();
  else if (screen === "backup") renderBackup();
  else if (screen === "unlock") renderUnlock();
  else {
    if (!views) { views = buildViews(ctx); $("views").replaceChildren(...Object.values(views).map((v) => v.root)); buildRail(); showTab(); }
    const v = views[tab];
    if (v) v.update(S);
    wallets.updateCard(S);
    wallets.badge($("pgWallet"), S, tab);
    renderRailBadges();
    maybeFirstRun();
  }
  if (screen !== "app" && screen !== "unlock") wallets.closePanel();
  else wallets.refreshPanel(S);
  placeCoin();
}

function renderRailBadges() {
  for (const b of $("rail").querySelectorAll(".rail-btn")) {
    const id = b.dataset.tab;
    let mark = null;
    if (id === "mining" && S.miner.phase !== "stopped") mark = S.miner.phase === "error" ? "bad" : S.miner.phase === "mining" ? "ok live" : "warn live";
    if (id === "dna" && S.chain.stage !== "ready") mark = S.chain.stage === "failed" ? "bad" : "warn";
    if (id === "security" && S.wallet && !S.wallet.backup_confirmed) mark = "warn";
    const old = b.querySelector(".dot");
    if (!mark) { if (old) old.remove(); continue; }
    if (old) old.className = "dot " + mark; else b.appendChild(h("span", { class: "dot " + mark }));
  }
}

// ------------------------------------------------------------------ pre-launch (mainnet)

function renderPrelaunch() {
  put($("prelaunch"), [S.app.network], () => {
    const card = h("div", { class: "card center-card wide lift" },
      h("div", { class: "prelaunch-top" }, emblem("lg"),
        h("div", null,
          h("span", { class: "t-label", text: "Mainnet" }),
          h("h1", { class: "t-h1", text: "The QUBIQOIN Network has not launched yet" }),
          h("p", { class: "t-lead", text: "There is no mainnet chain: its first block has not been made. So there are no coins, no balances, nothing to send and nothing to mine, and this wallet shows none of those." }))),
      notice("info", "Nothing here is pretending", "A wallet for a chain that does not exist would hold keys of nothing. This wallet refuses to create one, to start a DNA or to start mining on mainnet until the network is launched. The launch will be announced on qubiqoin.com; a new version of the wallet will carry the launch block."),
      h("div", { class: "cluster" },
        button("qubiqoin.com", { icon: "external", on: () => openLink("website") }),
        button("Documentation", { icon: "external", on: () => openLink("docs") })));
    return [card];
  });
}

export async function switchNetwork(network) {
  const r = await api("/api/network", { network });
  if (!r.restart) { toast("The wallet is on that network already."); return; }
  openModal({
    title: r.relaunched ? "Starting again on " + network : "Restart the wallet to use " + network,
    locked: true,
    body: h("p", { class: "muted", text: r.relaunched ? "The wallet closes and opens again on the chosen network. This window can be closed." : "The choice is saved. Quit the wallet and start it again: it will open on " + network + "." }),
    actions: r.relaunched ? [] : [button("Quit now", { kind: "btn-primary", on: quitApp })],
  });
}

// ------------------------------------------------------------------ onboarding

let onboardMode = "welcome";
function strengthMeter(input) {
  const bar = h("i"), meter = h("div", { class: "meter" }, bar), hint = h("div", { class: "field-hint" });
  let seq = 0;
  input.addEventListener("input", async () => {
    const mine = ++seq;
    if (!input.value) { bar.style.transform = "scaleX(0)"; hint.textContent = ""; return; }
    try {
      const s = await api("/api/password/strength", { password: input.value });
      if (mine !== seq) return;
      bar.style.transform = "scaleX(" + Math.min(1, s.bits / 90) + ")";
      meter.className = "meter " + (s.ok ? "good" : s.bits >= 40 ? "mid" : "");
      hint.textContent = s.ok ? "Strong enough: about " + Math.round(s.bits) + " bits. Longer is still better." : s.hint;
    } catch (e) { /* the hint is advice only */ }
  });
  return [meter, hint];
}

function openDnaSetup() {
  changeDna = true;
  $("dnaSetup")._memo = null;
  render();
}

function renderDnaSetup() {
  const st = S.settings;
  // Polls must leave the selection, custom address and focus intact.
  put($("dnaSetup"), [st.dna_setup_pending, st.dna_mode, st.light_nodes, st.allow_inbound, st.upnp], () => {
    let mode = st.dna_mode;
    const full = h("button", { class: "choice-btn", id: "setupFull", type: "button", on: { click: () => select("full") } },
      h("b", null, icon("dna"), "Full DNA", h("span", { class: "tag", text: "Default" })),
      h("span", { text: "Run a node on this computer. Download the whole chain and verify every block, transaction and signature. Storage grows over time." }));
    const light = h("button", { class: "choice-btn", id: "setupLight", type: "button", on: { click: () => select("light") } },
      h("b", null, icon("globe"), "Light DNA"),
      h("span", { text: "Use less disk space and bandwidth. The wallet checks headers and proofs locally and requests the blocks it needs from a node you choose." }));
    const inbound = h("input", { type: "checkbox", id: "setupInbound", checked: st.allow_inbound });
    const upnp = h("input", { type: "checkbox", id: "setupUpnp", checked: st.allow_inbound && st.upnp, disabled: !st.allow_inbound });
    inbound.addEventListener("change", () => {
      upnp.disabled = !inbound.checked;
      if (upnp.disabled) upnp.checked = false;
    });
    const fullOptions = h("div", { class: "dna-setup-options" },
      h("p", { class: "muted", text: "Your node finds peers automatically. It can download blocks with both options off." }),
      h("label", { class: "switch" }, inbound, h("span", null,
        h("b", { text: "Let other nodes connect to mine" }),
        h("small", { text: "Help peers sync by sharing public blocks and transactions." }))),
      h("label", { class: "switch" }, upnp, h("span", null,
        h("b", { text: "Ask my router to open the peer port" }),
        h("small", { text: "Uses UPnP or NAT-PMP. Only enable this on a network you manage." }))));
    const node = h("input", { id: "setupNode", type: "url", spellcheck: "false", autocomplete: "off",
      value: st.light_nodes[0] || st.suggested_light_node || "", maxlength: "208" });
    const lightOptions = h("div", { class: "dna-setup-options" },
      h("div", { class: "field" },
        h("label", { for: "setupNode", text: "Mainnet node API" }),
        h("div", { class: "field-row" }, node, st.suggested_light_node ? button("Use project node", { id: "setupPreset", on: () => {
          node.value = st.suggested_light_node;
          node.focus();
        } }) : null),
        h("div", { class: "field-hint", text: "Use the project node or enter a trusted HTTPS address. Local and private network nodes also support HTTP." })),
      h("p", { class: "muted", text: "The node can see your IP and requests, withhold data or delay payments. Your keys and signing stay on this computer." }));
    const submit = button("", { id: "setupConnect", kind: "btn-primary", on: async () => {
      const body = { mode };
      if (mode === "light") {
        body.node = node.value.trim();
        if (!body.node) { node.focus(); throw new Error("Enter the address of a Light DNA node."); }
      } else {
        body.full_settings = { allow_inbound: inbound.checked, upnp: inbound.checked && upnp.checked };
      }
      await api("/api/dna/mode", body);
      changeDna = false;
      await refreshNow();
    } });
    function select(next) {
      mode = next;
      full.setAttribute("aria-pressed", String(mode === "full"));
      light.setAttribute("aria-pressed", String(mode === "light"));
      fullOptions.hidden = mode !== "full";
      lightOptions.hidden = mode !== "light";
      setText(submit.querySelector("span"), mode === "full" ? "Start Full DNA" : "Use Light DNA");
    }
    select(mode);
    return h("div", { class: "card center-card wide lift" },
      h("div", { class: "prelaunch-top" }, emblem(""), h("div", null,
        h("span", { class: "t-label", text: S.app.network_name }),
        h("h1", { id: "dnaSetupTitle", class: "t-h2", text: "Choose how to verify payments" }),
        h("p", { class: "muted", text: st.dna_setup_pending ? "Downloads start after you choose. You can switch later on the DNA tab." : "Switch modes without deleting wallet files or previously downloaded blocks." }))),
      h("div", { class: "choice", role: "group", "aria-label": "Verification mode" }, full, light),
      fullOptions, lightOptions,
      h("div", { class: "cluster" }, submit, changeDna ? button("Cancel", { on: () => { changeDna = false; render(); } }) : null));
  });
}

function renderOnboard() {
  const root = $("onboard");
  const has = S.wallets.length > 0;
  put(root, [onboardMode, has, S.app.devnet], () => {
    const back = (to) => button("Back", { on: () => { onboardMode = to; render(); } });
    if (onboardMode === "create") {
      const name = h("input", { type: "text", maxlength: "40", value: has ? "Wallet " + (S.wallets.length + 1) : "Main wallet", autocomplete: "off" });
      const pw = h("input", { type: "password", autocomplete: "new-password" });
      const pw2 = h("input", { type: "password", autocomplete: "new-password" });
      const create = button("Create wallet", { kind: "btn-primary", on: async () => {
        if (pw.value !== pw2.value) throw new Error("The two passwords are not the same.");
        const r = await api("/api/wallets/create", { name: name.value, password: pw.value });
        pw.value = ""; pw2.value = "";
        backupTokens = { tokens: r.tokens, fixture: r.fixture, name: r.name };
        backupStep = "words"; adding = false; onboardMode = "welcome";
        await refreshNow();
      } });
      return [h("div", { class: "card center-card lift" },
        h("h1", { class: "t-h2", text: "Create a wallet" }),
        h("p", { class: "muted", text: "The password encrypts the wallet file on this computer. It is asked for when you open the wallet. It cannot be reset: only the recovery phrase you write down next can restore the wallet." }),
        field("Wallet name", name),
        h("div", { class: "field" }, h("label", { for: "newPw", text: "Password" }), Object.assign(pw, { id: "newPw" }), strengthMeter(pw)),
        field("Password again", pw2),
        h("div", { class: "cluster" }, create, back("welcome")))];
    }
    if (onboardMode === "restore") {
      const name = h("input", { type: "text", maxlength: "40", value: has ? "Wallet " + (S.wallets.length + 1) : "Restored wallet", autocomplete: "off" });
      const words = h("textarea", { rows: "5", autocomplete: "off", spellcheck: "false", autocapitalize: "off", placeholder: "word-12 word-07 word-55 ..." });
      const status = h("div", { class: "field-hint", text: "24 words, each followed by a hyphen and two digits. Positions written next to them (1. 2. 3.) may stay." });
      const pw = h("input", { type: "password", autocomplete: "new-password" });
      const birthday = h("input", { type: "number", min: "0", value: "0", inputmode: "numeric" });
      let seq = 0, timer = 0;
      words.addEventListener("input", () => {
        clearTimeout(timer);
        timer = setTimeout(async () => {
          const mine = ++seq;
          if (!words.value.trim()) { status.className = "field-hint"; status.textContent = "24 words, each followed by a hyphen and two digits."; words.removeAttribute("aria-invalid"); return; }
          try {
            const r = await api("/api/phrase/check", { phrase: words.value });
            if (mine !== seq) return;
            if (r.ok) { status.className = "field-hint ok"; status.textContent = "All 24 words and the checksum are right."; words.removeAttribute("aria-invalid"); }
            else { status.className = "field-error"; status.textContent = (r.position ? "Position " + r.position + ": " : "") + r.message; words.setAttribute("aria-invalid", "true"); }
          } catch (e) { /* checked again on Restore */ }
        }, 350);
      });
      const restore = button("Restore wallet", { kind: "btn-primary", on: async () => {
        await api("/api/wallets/restore", { name: name.value, password: pw.value, phrase: words.value, birthday: Number(birthday.value) || 0 });
        words.value = ""; pw.value = ""; adding = false; onboardMode = "welcome";
        toast("The wallet was restored. It is scanning the chain for its coins.");
        await refreshNow();
      } });
      return [h("div", { class: "card center-card lift" },
        h("h1", { class: "t-h2", text: "Restore from a recovery phrase" }),
        h("p", { class: "muted", text: "Type or paste the 24 words in order. The phrase is checked on this computer and is never sent anywhere." }),
        field("Wallet name", name),
        h("div", { class: "field" }, h("label", { for: "restoreWords", text: "Recovery phrase" }), Object.assign(words, { id: "restoreWords" }), status),
        h("div", { class: "field" }, h("label", { for: "restorePw", text: "A password for the wallet file on this computer" }), Object.assign(pw, { id: "restorePw" }), strengthMeter(pw)),
        field("Scan from block", birthday, "0 scans the whole chain, which always finds everything. A later height is faster if you know the wallet is younger."),
        h("div", { class: "cluster" }, restore, back("welcome")))];
    }
    return [h("div", { class: "card center-card lift" },
      h("div", { class: "prelaunch-top" }, emblem(""),
        h("div", null,
          h("span", { class: "t-label", text: S.app.devnet ? "Devnet: test coins without value" : S.app.network_name }),
          h("h1", { class: "t-h2", text: has ? "Add a wallet" : "Welcome to QBQ" }),
          h("p", { class: "muted", text: "A wallet for a public, post-quantum ledger. Your keys are made and kept on this computer; every spend is signed with two post-quantum signatures." }))),
      h("div", { class: "choice" },
        h("button", { class: "choice-btn", type: "button", id: "chooseCreate", on: { click: () => { onboardMode = "create"; render(); } } },
          h("b", null, icon("plus"), "Create a new wallet"), h("span", { text: "Makes a new recovery phrase of 24 words. You write it down, then confirm a few of the words." })),
        h("button", { class: "choice-btn", type: "button", id: "chooseRestore", on: { click: () => { onboardMode = "restore"; render(); } } },
          h("b", null, icon("key"), "Restore a wallet"), h("span", { text: "You have a QUBIQOIN recovery phrase already and want this computer to hold that wallet." }))),
      has ? h("div", { class: "cluster" }, button("Cancel", { on: () => { adding = false; render(); } }))
        : !S.app.devnet && !paired ? h("div", { class: "cluster" }, button("Change connection", { id: "changeDna", icon: "dna", on: openDnaSetup })) : null)];
  });
}

// ------------------------------------------------------------------ backup: show the words, then confirm some

function wordsGrid(tokens) {
  return h("div", { class: "words" }, tokens.map((t, i) => {
    const cut = t.lastIndexOf("-");
    return h("div", { class: "word" }, h("i", { text: String(i + 1) }), h("b", null, cut > 0 ? [t.slice(0, cut), h("em", { text: t.slice(cut) })] : t));
  }));
}
export const SAFE_PRACTICES = [
  ["Write it on paper, by hand.", "In order, with the number after every word. Check it twice."],
  ["Keep it offline.", "No photo, no screenshot, no cloud note, no e-mail, no password manager that syncs."],
  ["Keep it where fire, water and other people do not reach.", "Two copies in two places are better than one."],
  ["Never type it into a website or give it to a person.", "Nobody from QUBIQOIN will ever ask for it. Whoever has it has your coins."],
  ["The password is not a backup.", "It only opens the file on this computer. A new computer needs the phrase."],
];
function practices() {
  return h("ul", { class: "practices" }, SAFE_PRACTICES.map(([a, b]) => h("li", null, h("b", { text: a }), " ", b)));
}

function renderBackup() {
  const root = $("backup"), b = backupTokens;
  put(root, [backupStep, b.name, b.fixture], () => {
    if (backupStep === "words") {
      const sure = h("input", { type: "checkbox" });
      const next = button("Continue", { kind: "btn-primary", disabled: true, on: async () => { backupStep = "quiz"; render(); } });
      sure.addEventListener("change", () => { next.disabled = !sure.checked; });
      return [h("div", { class: "card center-card wide lift" },
        h("div", { class: "card-head" }, h("h1", { class: "t-h2", text: "Your recovery phrase" }), b.fixture ? h("span", { class: "sample-mark", text: "Sample words, not a real phrase" }) : null),
        h("p", { class: "muted", text: "These 24 words are the wallet. Anyone who has them can spend its coins, and without them a lost or broken computer means the coins are gone." }),
        notice("info", "The two digits after every word are part of the phrase", "Each line is a word, a hyphen and a number from 00 to 63, for example orbit-42. Write the number with its word. A phrase without the numbers cannot restore the wallet."),
        wordsGrid(b.tokens),
        h("h3", { class: "card-title" }, icon("security"), "Safe practice"),
        practices(),
        h("label", { class: "switch" }, sure, h("span", null, h("b", { text: "I wrote down all 24 words with their numbers, in order" }), h("small", { text: "Next, the wallet asks for four of them to make sure the copy is right." }))),
        h("div", { class: "cluster" }, next))];
    }
    const holder = h("div", { class: "quiz" });
    const inputs = [];
    api("/api/wallets/backup-quiz", {}).then((q) => {
      holder.replaceChildren(...q.positions.map((p) => {
        const input = h("input", { type: "text", autocomplete: "off", spellcheck: "false", autocapitalize: "off", placeholder: "word-00", data: { position: String(p) } });
        inputs.push(input);
        return field("Word number " + p, input);
      }));
      if (inputs[0]) inputs[0].focus();
    }).catch(fail);
    const check = button("Confirm backup", { kind: "btn-primary", on: async () => {
      const answers = inputs.map((i) => ({ position: Number(i.dataset.position), token: i.value }));
      const r = await api("/api/wallets/confirm-backup", { answers });
      if (!r.ok) {
        for (const i of inputs) { if (r.wrong.includes(Number(i.dataset.position))) i.setAttribute("aria-invalid", "true"); else i.removeAttribute("aria-invalid"); }
        throw new Error("Not right at position " + r.wrong.join(", ") + ". Look at your paper copy, including the number after the word.");
      }
      backupTokens = null;
      toast("Backup confirmed.");
      await refreshNow();
    } });
    return [h("div", { class: "card center-card lift" },
      h("h1", { class: "t-h2", text: "Confirm your backup" }),
      h("p", { class: "muted", text: "Type these four words from your paper copy, each with its hyphen and two digits." }),
      holder,
      h("div", { class: "cluster" }, check,
        button("Show the words again", { on: () => { backupStep = "words"; render(); } }),
        button("Do this later", { kind: "btn-ghost", on: async () => {
          if (!(await confirmModal({ title: "Leave the backup unconfirmed?", text: "The wallet will work, and it will keep reminding you. Until the backup is confirmed, nobody knows whether your paper copy is right.", ok: "Leave it for now" }))) return;
          backupTokens = null; render();
        } })))];
  });
}

/* Confirming the backup later: the words are shown again after the password is typed. */
export async function startBackupCheck() {
  const tokens = await revealFlow("Show the recovery phrase to confirm the backup");
  if (!tokens) return;
  backupTokens = { tokens: tokens.tokens, fixture: tokens.fixture, name: S.wallet ? S.wallet.name : "" };
  backupStep = "words";
  render();
}
/* Asks for the password again and returns the words (or null). */
export function revealFlow(title) {
  return new Promise((resolve) => {
    let done = false;
    const pw = h("input", { type: "password", autocomplete: "current-password" });
    const finish = (v) => { if (done) return; done = true; closeModal(); resolve(v); };
    const go2 = button("Continue", { kind: "btn-primary", on: async () => {
      const r = await api("/api/security/reveal", { password: pw.value });
      pw.value = "";
      finish(r);
    } });
    pw.addEventListener("keydown", (e) => { if (e.key === "Enter") go2.click(); });
    openModal({
      title,
      body: [notice("warn", "Make sure nobody can see your screen", "No camera, no screen sharing, no remote-control program, nobody behind you. The words will be on screen."), field("Password of this wallet", pw)],
      actions: [button("Cancel", { on: () => finish(null) }), go2],
      onClose: () => { if (!done) { done = true; resolve(null); } },
    });
  });
}

// ------------------------------------------------------------------ unlock

/* The lock screen of the active wallet (ui/wallets.js): its name and network, the password
   with show/hide and a Caps Lock warning, and the other wallets of this computer. */
function renderUnlock() {
  wallets.renderLock($("unlock"), S);
}

// ------------------------------------------------------------------ wallet switcher

/* The wallets of this computer behind the chip (ui/wallets.js): each with its lock state and
   balance, the total of the unlocked ones, one click to switch. */
$("walletChip").addEventListener("click", () => { if (S) wallets.togglePanel(S); });
$("pgWallet").addEventListener("click", () => { if (S) wallets.togglePanel(S); });
document.addEventListener("pointerdown", (e) => { const box = $("switcher"); if (!box.hidden && !box.contains(e.target) && !$("walletChip").contains(e.target) && !$("pgWallet").contains(e.target)) wallets.closePanel(); });

// ------------------------------------------------------------------ first run: the DNA question

let firstRunShown = false;
function maybeFirstRun() {
  if (paired || S.settings.dna_mode === "light") return;
  if (firstRunShown || S.settings.first_run_done || !$("modal").hidden || backupTokens) return;
  firstRunShown = true;
  const inbound = h("input", { type: "checkbox", checked: true });
  const upnp = h("input", { type: "checkbox" });
  const dev = S.app.devnet;
  openModal({
    title: "Your DNA", locked: true,
    body: [
      h("p", { class: "muted", text: "This wallet runs its own DNA: a full node that downloads the chain and checks every block itself, so the wallet has to trust nobody. That is the default, and it is running now." }),
      dev ? notice("info", "Devnet stays on this computer", "On Devnet the DNA listens on this computer only and never asks your router for anything, whatever is chosen here.") : null,
      h("label", { class: "switch" }, inbound, h("span", null, h("b", { text: "Let other DNAs connect to mine" }), h("small", { text: "Your DNA then helps others join and stay in sync. It shares blocks and transactions, which are public anyway; it never shares anything of your wallet." }))),
      h("label", { class: "switch" }, upnp, h("span", null, h("b", { text: "Ask my router to open the port (UPnP or NAT-PMP)" }), h("small", { text: "Off unless you turn it on. Most home routers block incoming connections; with this, the DNA asks the router to let them through to this computer on one port. Leave it off if you are not sure, or on a network that is not yours." }))),
      h("p", { class: "faint", text: "Both can be changed later on the DNA tab. If disk space is short, Light DNA is one switch away there." }),
    ],
    actions: [button("Continue", { kind: "btn-primary", on: async () => { await api("/api/dna/inbound", { allow_inbound: inbound.checked, upnp: upnp.checked && inbound.checked }); closeModal(); await refreshNow(); } })],
  });
}

// ------------------------------------------------------------------ lock, quit

export async function lockNow() { try { await api("/api/lock", {}); await refreshNow(); } catch (e) { fail(e); } }
export async function quitApp() {
  const mining = S && S.miner.phase !== "stopped";
  if (!(await confirmModal({ title: "Quit QBQ Wallet?", text: (mining ? "Mining stops. " : "") + "Your wallet will lock and wait for the miner and node to stop.", ok: "Quit" }))) return;
  tone("close");
  await new Promise(done => setTimeout(done, 300));
  openModal({ title: "Stopping", locked: true, body: h("p", { class: "muted", text: "Stopping the miner and the DNA in order. This window can be closed when the wallet has ended." }) });
  try { await api("/api/quit", {}); } catch (e) { /* the server is going away */ }
}
$("lockBtn").addEventListener("click", lockNow);
$("quitBtn").addEventListener("click", quitApp);
$("syncPill").addEventListener("click", () => { if (S && S.unlocked) go("dna"); });

// ------------------------------------------------------------------ command panel (Ctrl+K)

function commands() {
  const list = TABS.filter((t) => t.id && availableTab(t)).map((t) => ({ group: "Sections", label: t.label, hint: t.sub, icon: t.icon, run: () => go(t.id) }));
  list.push({group:"Website", label:"News", hint:"Open qubiqoin.com in your browser", icon:"external", run:() => openLink("news")});
  if (!paired) for (const j of shortcuts) {
    list.push({group:"Shortcuts", label:j.label, hint:TABS.find(t => t.id === j.tab).title, icon:j.icon, run:() => openShortcut(j)});
  }
  const m = S.miner.phase;
  list.push(
    { group: "Commands", label: "Lock the wallet", hint: "Keys leave memory; mining continues", icon: "lock", run: lockNow },
    { group: "Commands", label: "Switch wallet", hint: "The wallets of this computer and the total of the unlocked ones", icon: "wallet", run: () => wallets.togglePanel(S) },
    { group: "Commands", label: "Lock all wallets", hint: "Every unlocked wallet; mining continues", icon: "lock", run: async () => { await api("/api/lock", { all: true }); await refreshNow(); } },
    { group: "Commands", label: "Switch theme", hint: "Light or dark", icon: "theme", run: () => window.qbqToggleTheme() },
    { group: "Commands", label: "New receiving address", hint: "A fresh address with its QR code", icon: "receive", run: async () => { go("receive"); await api("/api/receive/new", { label: "" }); await refreshNow(); } },
    { group: "Commands", label: m === "stopped" || m === "error" ? "Open Mining to start" : "Stop mining", hint: "Mining: " + S.miner.phase_words, icon: "mining", run: async () => { if (m === "stopped" || m === "error") go("mining"); else { await api("/api/mining/stop", {}); await refreshNow(); } } },
    { group: "Commands", label: "Quit", hint: "Stops the miner and the DNA in order", icon: "power", run: quitApp });
  return list;
}
let cmdSel = 0, cmdShown = [];
function renderCmd() {
  const q = $("cmdkInput").value.trim().toLowerCase();
  cmdShown = commands().filter((c) => !q || c.label.toLowerCase().includes(q) || c.hint.toLowerCase().includes(q));
  cmdSel = Math.min(cmdSel, Math.max(0, cmdShown.length - 1));
  const out = [];
  let group = "";
  cmdShown.forEach((c, i) => {
    if (c.group !== group) { group = c.group; out.push(h("div", { class: "cmdk-h", text: group })); }
    out.push(h("button", { class: "cmdk-it", type: "button", role: "option", "aria-selected": i === cmdSel ? "true" : "false", on: { click: () => runCmd(i), pointermove: () => { if (cmdSel !== i) { cmdSel = i; renderCmd(); } } } },
      h("span", { class: "cmdk-ic" }, icon(c.icon)), h("span", { class: "cmdk-t" }, h("b", { text: c.label }), h("small", { text: c.hint }))));
  });
  if (!cmdShown.length) out.push(h("div", { class: "cmdk-none", text: "Nothing matches." }));
  $("cmdkList").replaceChildren(...out);
}
function openCmd() { if (!S || !S.unlocked) return; $("cmdk").hidden = false; $("cmdkInput").value = ""; cmdSel = 0; renderCmd(); $("cmdkInput").focus(); }
function closeCmd() { $("cmdk").hidden = true; }
async function runCmd(i) { const c = cmdShown[i]; closeCmd(); if (c) { try { await c.run(); } catch (e) { fail(e); } } }
$("cmdBtn").addEventListener("click", openCmd);
$("cmdkVeil").addEventListener("click", closeCmd);
$("cmdkInput").addEventListener("input", () => { cmdSel = 0; renderCmd(); });
document.addEventListener("keydown", (e) => {
  if (!paired && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") { e.preventDefault(); if ($("cmdk").hidden) openCmd(); else closeCmd(); return; }
  if (!$("cmdk").hidden) {
    if (e.key === "Escape") { e.preventDefault(); closeCmd(); }
    else if (e.key === "ArrowDown") { e.preventDefault(); cmdSel = Math.min(cmdShown.length - 1, cmdSel + 1); renderCmd(); }
    else if (e.key === "ArrowUp") { e.preventDefault(); cmdSel = Math.max(0, cmdSel - 1); renderCmd(); }
    else if (e.key === "Enter") { e.preventDefault(); runCmd(cmdSel); }
    return;
  }
  if (e.key === "Escape" && !$("modal").hidden && !$("modal").dataset.locked) { e.preventDefault(); closeModal(); }
});

// ------------------------------------------------------------------ what the views get

const ctx = {
  paired, tone, sounds,
  h, icon, svgEl, put, setText, api, toast, fail, openModal, closeModal, confirmModal, button, field, notice, pill, hashbox, copyChecked,
  qbq, int, hashrate, bytes, duration, when, go, refreshNow, openLink, switchNetwork, lockNow, startBackupCheck, revealFlow, wordsGrid, practices, drawQr, emblem, placeCoin,
  state: () => S,
  // Called with every polled state, whichever screen is shown (the dashboard, the live map).
  onState: (f) => listeners.push(f),
};
initLive(ctx);
const dash = initDash(ctx);
$("dashBtn").addEventListener("click", () => dash.toggle());
const wallets = walletsUi(ctx, { onAdd: () => { adding = true; onboardMode = "welcome"; render(); }, go });
ctx.walletsCard = wallets.card;
ctx.deleteWallet = wallets.deleteFlow;

async function start() {
  if (pairing) {
    token = pairing; pairing = "";
    try {
      const result = await api("/api/chrome/redeem", {});
      token = result.token;
      sessionStorage.setItem(TOKEN_KEY, token);
      sessionStorage.setItem("chrome-paired", "1");
      tab = "overview";
    } catch { showFatal("Pairing failed. Use a new code from the desktop wallet."); return; }
  }
  await refresh(); schedule();
}
start();
