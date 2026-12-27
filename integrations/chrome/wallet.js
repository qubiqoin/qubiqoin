import { addressNetwork, drawQidCard } from "./qid-card.js";
import { qrMatrix } from "./qrcode.js";
import { MAP, landDots, project } from "./worldmap.js";
import { sounds, tone } from "./audio.js";
import { payments } from "./payments.js";
import { exchange } from "./exchange.js";

const $ = id => document.getElementById(id);
function el(tag, text, cls) {
  const result = document.createElement(tag);
  if (text !== undefined) result.textContent = text;
  if (cls) result.className = cls;
  return result;
}
const glyphs = {
  sun: "M12 2v2m0 16v2M2 12h2m16 0h2M4.9 4.9l1.4 1.4m11.4 11.4 1.4 1.4M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4M17 12a5 5 0 1 1-10 0 5 5 0 0 1 10 0",
  moon: "M20.6 14A9 9 0 0 1 10 3.4 9 9 0 1 0 20.6 14Z",
  news: "M5 4h16v14a2 2 0 0 1-2 2H5V4Zm0 16a2 2 0 0 1-2-2V9M9 8h8m-8 4h8m-8 4h4",
  key: "M14 14a6 6 0 1 0-4-4L2 18v4h5v-4h4v-2zM16 7h.1",
  home: "M5 6h15v14H5a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3h12v3M20 10h-6v6h6M16 13h.1",
  card: "M3 4h18v16H3zM7 9h2v2H7zM6 16q2-4 4 0M14 9h4M14 13h4",
  swap: "M3 8h17l-4-4m5 12H4l4 4", world: "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M2 12h20M12 2q-9 10 0 20 9-10 0-20",
  link: "M10 14l4-4M8 11l-3 3a4 4 0 0 0 5 6l4-4M16 13l3-3a4 4 0 0 0-5-6l-4 4",
  eye: "M2 12q10-16 20 0-10 16-20 0M15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0",
  hide: "M3 3l18 18M4 9l-2 3q6 10 14 6M9 5q7-2 13 7l-2 3",
  copy: "M9 9h12v12H9zM5 15H3V3h12v2", expand: "M14 3h7v7M21 3 11 13M9 4H4v16h16v-5",
  receive: "M19 5 5 19M5 8v11h11", send: "M5 19 19 5M8 5h11v11",
  reward: "M4 21 17 7M8 4q10 1 12 12l-5-6-7-6ZM15 6l2-2 3 3-2 2",
  refresh: "M20 4v6h-6M4 20v-6h6M20 10a8 8 0 0 0-15-2M4 14a8 8 0 0 0 15 2",
  save: "M12 2v13m-5-5 5 5 5-5M4 16v5h16v-5",
  mute: "M3 9h4l5-5v16l-5-5H3zM16 10l5 5m0-5-5 5",
  sound: "M3 9h4l5-5v16l-5-5H3zM16 9q3 3 0 6M19 6q6 6 0 12",
};
function icon(name) {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg"), path = document.createElementNS(ns, "path");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  path.setAttribute("d", glyphs[name]);
  path.setAttribute("fill", "none");
  path.setAttribute("stroke", "currentColor");
  path.setAttribute("stroke-width", "1.8");
  path.setAttribute("stroke-linejoin", "round");
  path.setAttribute("stroke-linecap", "round");
  svg.append(path);
  return svg;
}
for (const node of document.querySelectorAll("[data-icon]")) node.prepend(icon(node.dataset.icon));
for (const hero of document.querySelectorAll(".hero")) {
  const canvas = el("canvas");
  canvas.width = 720; canvas.height = 360;
  const ctx = canvas.getContext("2d");
  ctx.lineWidth = 1.75;
  for (let i = 0; i < 21; i++) {
    ctx.strokeStyle = "rgba(255,48,70," + (.63 - i * .03) + ")";
    ctx.beginPath();
    const radius = 58 + i * 10;
    for (let side = 0; side <= 6; side++) {
      const angle = Math.PI * (side / 3 + .085 + i * .005);
      ctx.lineTo(743 + radius * Math.cos(angle), 110 + radius * Math.sin(angle));
    }
    ctx.stroke();
  }
  hero.append(canvas);
}

const validName = value => typeof value === "string" && /^(?=[a-z0-9-]{3,32}\.q$)[a-z0-9]+(-[a-z0-9]+)*\.q$/.test(value);
const mainnet = address => addressNetwork(address) === "mainnet";
const amount = n => Number.isSafeInteger(n) && n >= 0 && n <= 2100000000000000;
const format = n => Math.floor(n / 1e8).toLocaleString("en-US") + "." + String(n % 1e8).padStart(8, "0");
const number = n => Number.isSafeInteger(n) && n >= 0 ? n.toLocaleString("en-US") : "—";
const short = s => s.slice(0, 9) + "…" + s.slice(-7);
let selected = "home", watch = null, data = null, hide = false, audio = false, revision = 0, noticeTimer;
let refreshTimer, pendingTimer;
function notice(text, error = false) {
  clearTimeout(noticeTimer);
  $("notice").hidden = !text;
  $("notice").textContent = text;
  $("notice").classList.toggle("error", error);
  if (text) noticeTimer = setTimeout(() => notice(""), error ? 8000 : 3000);
}
async function api(path, hex) {
  if (hex !== undefined && (path !== "tx" || hex.length > 600000 || !/^[a-f0-9]+$/.test(hex))) throw new Error();
  return walletRequest(path, hex === undefined ? undefined : JSON.stringify({ hex }));
}
async function announce(signed) {
  const body = JSON.stringify(signed);
  if (signed?.action?.kind !== "cancel" || !/^[0-9a-f]{64}$/.test(signed.action.id) ||
      !signed.key || !signed.ml || !signed.slh || body.length > 100000) throw new Error();
  return walletRequest("market", body);
}
async function walletRequest(path, body) {
  const res = await fetch("https://api.qubiqoin.com/v1/" + path, {
    ...body === undefined ? { method: "GET" } : {
      method: "POST", headers: { "Content-Type": "application/json", "X-QBQ-Wallet": "chrome-v1" },
      body,
    },
    credentials: "omit", redirect: "error", cache: "no-store",
    referrerPolicy: "no-referrer", signal: AbortSignal.timeout(9000),
  });
  if (!res.ok || !res.headers.get("Content-Type")?.includes("application/json")) throw new Error("Unavailable");
  const reader = res.body.getReader(), decoder = new TextDecoder();
  let size = 0, text = "";
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.length;
    if (size > 1024 * 1024) { await reader.cancel(); throw new Error("Oversized answer"); }
    text += decoder.decode(value, { stream: true });
  }
  return JSON.parse(text + decoder.decode());
}
async function target(name) {
  if (!validName(name)) throw new Error();
  const label = name.slice(0, -2);
  const result = await api("name/" + label);
  if (result?.name !== label || result.state !== "active" || !mainnet(result.target)) throw new Error();
  return result.target;
}
function showCard(checking = false) {
  $("cardReady").hidden = !watch;
  $("cardEmpty").hidden = !!watch;
  if (!watch) return;
  const { address } = watch;
  // Watch addresses stay pinned. A moved or unverified alias cannot silently relabel a card.
  const name = checking ? "" : data?.name || "";
  $("save").disabled = checking && !!watch.name;
  $("address").textContent = address;
  drawQidCard($("art"), { name, address, network: "mainnet", matrix: qrMatrix(address) });
}
function showPendingNet() {
  const n = data?.net;
  const display = !!watch && !!n && !hide && !document.hidden && selected === "home";
  $("pendingNet").hidden = !display;
  $("pendingNet").textContent = display
    ? "Pending net · " + (n > 0 ? "+" : "−") + format(Math.abs(n)) + " QBQ · Unconfirmed" : "";
}
function clearPendingNet() {
  clearTimeout(pendingTimer);
  if (data) data.net = null;
  showPendingNet();
}
function showBalance() {
  local.render();
  showPendingNet();
  $("start").hidden = !!watch;
  $("portfolio").hidden = !watch;
  if (!watch) return;
  $("alias").textContent = (data?.name ? data.name + "  ·  " : "") + short(watch.address);
  const [whole, fraction] = hide ? ["••••"] : data ? format(data.balance).split(".") : ["—"];
  $("balance").classList.toggle("compact", whole.length > 7);
  $("balance").replaceChildren(whole, el("small", fraction ? "." + fraction : ""), el("span", " QBQ"));
  $("privacy").replaceChildren(icon(hide ? "hide" : "eye"));
  $("privacy").setAttribute("aria-label", hide ? "Show amounts" : "Hide amounts");
  const history = $("history");
  history.replaceChildren();
  if (!data?.txs?.length) {
    history.append(el("p", !data ? "Balance unavailable. Tap refresh to retry." :
      data.txs ? "No confirmed activity yet." : "Activity unavailable.", "hint"));
    return;
  }
  for (const tx of data.txs) {
    const net = tx.received - tx.sent;
    const mining = tx.kind === "reward", outgoing = net < 0;
    const row = el("div", undefined, "flow " + (mining ? "reward" : outgoing ? "out" : "in"));
    const symbol = el("i"), description = el("div"), figures = el("div", undefined, "amount");
    symbol.append(icon(mining ? "reward" : outgoing ? "send" : "receive"));
    description.append(el("b", mining ? "Mining reward" : outgoing ? "Sent" : net === 0 ? "Transfer" : "Received"),
      el("small", new Date(tx.time * 1000).toLocaleString("en-US", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })));
    const value = (outgoing ? "−" : "+") + format(Math.abs(net)).replace(/0+$/, "").replace(/\.$/, "");
    figures.append(el("b", hide ? "•••• QBQ" : value + " QBQ"), el("small", number(tx.confirmations) + " confirmations"));
    row.append(symbol, description, figures);
    history.append(row);
  }
}
function network(net) {
  const rows = net?.network === "mainnet" && net.geography === "country" && Array.isArray(net.countries)
    ? net.countries.filter(r => typeof r?.country === "string" && /^[A-Z]{2}$/.test(r.country) && amount(r.nodes) && r.nodes > 0)
      .slice(0, 250).sort((a, b) => b.nodes - a.nodes) : [];
  $("countries").replaceChildren();
  $("nodes").textContent = net?.network === "mainnet" && Array.isArray(net.nodes) ? number(net.nodes.length) : "—";
  $("count").textContent = rows.length ? number(rows.length) : "—";
  $("networkNote").textContent = rows.length ? "One observer’s view. Dots mark country centers." : "Country data unavailable.";
  const ctx = $("world").getContext("2d");
  ctx.clearRect(0, 0, MAP.width, MAP.height);
  ctx.fillStyle = "#73737b";
  for (const [x, y] of landDots()) ctx.fillRect(x, y, 3, 3);
  const regions = new Intl.DisplayNames(["en"], { type: "region" });
  for (const entry of rows) {
    const { country, lat, lon, nodes } = entry;
    const flag = String.fromCodePoint(...Array.from(country, c => 0x1f1e6 + c.charCodeAt(0) - 65));
    const row = el("div", undefined, "row country");
    row.append(el("span", flag, "flag"), el("span", regions.of(country) || country),
      el("b", number(nodes) + (nodes === 1 ? " node" : " nodes")));
    $("countries").append(row);
    if (!Number.isInteger(lat) || !Number.isInteger(lon) || Math.abs(lat) > 90 || Math.abs(lon) > 180) continue;
    const [x, y] = project(lon, Math.min(MAP.latTop, Math.max(MAP.latBottom, lat)));
    const r = Math.min(11, 3 + Math.sqrt(nodes));
    for (const [radius, color] of [[r + 6, "#ff304644"], [r, "#ff3046"]]) {
      ctx.fillStyle = color; ctx.beginPath(); ctx.arc(x, y, radius, 0, Math.PI * 2); ctx.fill();
    }
  }
}

async function refresh() {
  clearTimeout(refreshTimer);
  if (document.hidden) return;
  const ticket = ++revision;
  const view = selected, pinned = watch;
  const account = pinned && (view === "home" || view === "card");
  const tracked = ["home", "card", "outcome", "reconcile"].includes(view) && local.pendingId();
  const path = account && "address/" + pinned.address;
  for (const btn of document.querySelectorAll(".refresh")) btn.disabled = true;
  const [info, net, balance, recent, resolved, receipt] = await Promise.all([
    api("info").catch(() => null),
    view === "network" ? api("netmap").catch(() => null) : null,
    account ? api(path).catch(() => null) : null,
    account ? api(path + "/txs?limit=5").catch(() => null) : null,
    account && pinned.name ? target(pinned.name).catch(() => null) : null,
    tracked ? api("tx/" + tracked).catch(() => null) : null,
  ]);
  if (ticket !== revision) return;
  for (const btn of document.querySelectorAll(".refresh")) btn.disabled = false;
  const online = info?.chain_id === "qubiqoin-mainnet-1" && info.network === "mainnet" && amount(info.height);
  const synced = online && info.synced === true;
  // Schedule after the last reply to avoid piling up requests on a slow node.
  if (!document.hidden) refreshTimer = setTimeout(refresh, account || tracked ? 5000 : 60000);
  $("state").textContent = online ? "Mainnet" : "Offline";
  $("state").classList.toggle("live", online);
  $("tip").textContent = online ? number(info.height) : "—";
  $("height").textContent = online ? "Block " + number(info.height) : "";
  if (view === "network") network(online ? net : null);
  if (synced && tracked && tracked === local.pendingId()) {
    // A mempool observation or a missing reply never releases a pending send.
    local.reconcile(receipt).catch(() => {});
  }
  if (!account) return;
  const txs = Array.isArray(recent?.txs) ? recent.txs.slice(0, 5).filter(t => amount(t?.sent) && amount(t.received)
    && amount(t.confirmations) && amount(t.time) && t.time < 8640000000000) : null;
  data = online && balance?.address === pinned.address && amount(balance.balance?.confirmed)
    ? { balance: balance.balance.confirmed, name: resolved === pinned.address ? pinned.name : "", txs } : null;
  clearPendingNet();
  const delta = balance?.balance?.unconfirmed;
  if (view === "home" && data && synced && !document.hidden && Number.isSafeInteger(delta) &&
      delta !== 0 && amount(Math.abs(delta)) && !(tracked && receipt?.txid === tracked && receipt.status === "confirmed")) {
    // This is the signed net change for the address, never spendable balance.
    data.net = delta;
    pendingTimer = setTimeout(clearPendingNet, 12000);
  }
  if (pinned.name && !data?.name) notice("Q-ID changed or unavailable. Showing the saved address only.", true);
  showBalance();
  if (view === "card") showCard();
}

function go(page) {
  clearPendingNet();
  local.navigate(page);
  selected = page;
  $("code").value = "";
  $("entry").value = "";
  notice("");
  for (const section of document.querySelectorAll("main section")) section.hidden = section.id !== page;
  for (const button of document.querySelectorAll("[data-tab]")) {
    const tab = ["create", "restore", "watchOnly", "send", "security", "outcome"].includes(page) ? "home" : page;
    if (button.dataset.tab === tab) button.setAttribute("aria-current", "page");
    else button.removeAttribute("aria-current");
  }
  document.querySelector("main").scrollTop = 0;
  document.querySelector(".shell").classList.toggle("market-wide", page === "exchange");
  market.navigate(page === "exchange");
  if (page === "home") showBalance();
  if (page === "card") showCard(true);
  refresh();
}
function updateWatch(value) {
  const next = mainnet(value?.address) ? { address: value.address, name: validName(value.name) ? value.name : "" } : null;
  if (watch?.address === next?.address && watch?.name === next?.name) return;
  watch = next;
  data = null;
  $("art").width = 1;
  for (const id of ["address", "balance", "alias", "history"]) $(id).replaceChildren();
  if (selected === "home" || selected === "card") go(selected);
  else if (selected === "exchange") market.changed();
}
for (const btn of document.querySelectorAll("[data-tab], [data-page]")) btn.onclick = () => go(btn.dataset.tab || btn.dataset.page);
for (const btn of document.querySelectorAll(".refresh")) btn.onclick = refresh;
$("watch").onsubmit = async event => {
  event.preventDefault();
  const value = $("entry").value.trim();
  const name = validName(value.toLowerCase()) ? value.toLowerCase() : "";
  if (!name && !mainnet(value)) return notice("Enter a valid mainnet address or a Q-ID ending in .q.", true);
  const button = $("watch").querySelector("button");
  button.disabled = true;
  try {
    const address = name ? await target(name) : value;
    if (!["home", "watchOnly"].includes(selected) || value !== $("entry").value.trim()) return;
    const next = { name, address };
    await chrome.storage.local.set({ watch: next });
    updateWatch(next);
    if (selected === "watchOnly") go("home");
  } catch { notice("Could not verify an active Q-ID. Check the name and connection.", true); }
  finally { button.disabled = false; }
};
$("privacy").onclick = () => { hide = !hide; showBalance(); };
$("forget").onclick = async () => {
  if (local.hasWallet()) return local.open();
  await chrome.storage.local.remove("watch");
  updateWatch(null);
};
$("copy").onclick = $("copyCard").onclick = async () => {
  try { await navigator.clipboard.writeText(watch.address); notice("Address copied."); }
  catch { notice("Select the address on your card to copy it.", true); }
};
$("save").onclick = () => {
  const link = el("a");
  link.download = (data?.name || "qbq-payment-card") + ".png";
  link.href = $("art").toDataURL("image/png");
  link.click();
};
$("expand").onclick = () => chrome.tabs.create({ url: chrome.runtime.getURL("wallet.html" + (selected === "exchange" ? "#exchange" : "")) });
$("explore").onclick = () => chrome.tabs.create({ url: "https://qubiqoin.com/explorer/#/address/" + watch.address });
$("linkForm").onsubmit = async event => {
  event.preventDefault();
  const match = /^QBQ-([1-9][0-9]{3,4})-([0-9a-f]{32})$/.exec($("code").value);
  $("code").value = "";
  if (!match || Number(match[1]) < 1024 || Number(match[1]) > 65535) {
    return notice("Use a new pairing code from your desktop wallet.", true);
  }
  try {
    await chrome.tabs.create({ url: "http://127.0.0.1:" + match[1] + "/chrome#pair-" + match[2] });
    notice("Check the new local tab for pairing status.");
  } catch { notice("Could not open a local tab. Check your desktop wallet.", true); }
};
function setTheme(theme) {
  const light = theme === "light";
  document.documentElement.dataset.theme = light ? "light" : "dark";
  $("wordmark").src = light ? "qubiqoin-lockup-horizontal-light.svg" : "qubiqoin-lockup-horizontal-dark.svg";
  $("theme").setAttribute("aria-label", light ? "Switch to dark theme" : "Switch to light theme");
  $("theme").replaceChildren(icon(light ? "moon" : "sun"));
  if (selected === "card" && watch) showCard($("save").disabled);
}
$("theme").onclick = () => {
  const theme = document.documentElement.dataset.theme === "dark" ? "light" : "dark";
  setTheme(theme);
  chrome.storage.local.set({ theme });
};
function setSound(on) {
  audio = on === true;
  sounds(audio);
  $("sound").setAttribute("aria-pressed", String(audio));
  $("sound").setAttribute("aria-label", audio ? "Mute sound" : "Enable sound");
  $("sound").replaceChildren(icon(audio ? "sound" : "mute"));
  tone("open");
}
$("sound").onclick = () => { setSound(!audio); chrome.storage.local.set({ audio }); };
const local = payments({ $, el, api, target, validName, mainnet, amount, format, notice, go, tone, updateWatch, watch: () => watch });
const market = exchange({ $, el, api, announce, local, go });
await Promise.all([document.fonts.load('700 24px "Space Grotesk"'), document.fonts.load('400 13px "JetBrains Mono"')]);
await chrome.storage.local.setAccessLevel({ accessLevel: "TRUSTED_CONTEXTS" });
const saved = await chrome.storage.local.get(["watch", "audio", "vault", "pending", "theme"]);
local.hydrate(saved);
setSound(saved.audio);
setTheme(saved.theme);
chrome.storage.onChanged.addListener((changes, area) => {
  if (area !== "local") return;
  if (changes.vault || changes.pending) local.changed(changes);
  if (changes.pending) clearPendingNet();
  if (changes.vault) market.changed();
  if (changes.marketPending) market.pending(changes.marketPending.newValue);
  if (changes.watch) updateWatch(changes.watch.newValue);
  if (changes.theme) setTheme(changes.theme.newValue);
  if (changes.audio && changes.audio.newValue !== audio) setSound(changes.audio.newValue);
});
if (mainnet(saved.watch?.address)) updateWatch(saved.watch);
else go("home");
if (location.hash === "#exchange") go("exchange");
document.querySelector(".shell").inert = false;
document.addEventListener("visibilitychange", () => {
  clearTimeout(refreshTimer);
  clearPendingNet();
  if (document.hidden) revision++;
  else refresh();
});
