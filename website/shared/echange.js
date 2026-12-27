// Public archive. No signing, order entry, price discovery or wallet connection.
import { config, get, html, setHTML, isHash, fmtQBQ, fmtBTC, shortHash, utc } from "./api.js";
import { readArchive } from "./market-window.js";

const $ = id => document.getElementById(id);
const set = (id,text) => { $(id).textContent = text; };
const now = () => Math.floor(Date.now()/1000);
const dialog = $("market-details");
let records = null, newest = 0, page = 0, filter = "all", busy = false, lastRender = "";
const size = 8;
const state = r => r.state === "cancelled" ? "Cancelled" : r.expires <= now() || r.state === "expired" ? "Expired" : "Archived";

let nextTransition = Infinity;
function render() {
  nextTransition = Infinity;
  const at = now();
  for (const r of records || []) {
    if (r.state !== "cancelled" && r.expires > at) nextTransition = Math.min(nextTransition,r.expires);
    nextTransition = Math.min(nextTransition,r.expires + 86400);
  }
  const q = $("request-search").value.trim().toLowerCase();
  const matches = (records || []).filter(r => (filter === "all" || state(r).toLowerCase() === filter) && r.id.includes(q));
  const pages = Math.max(1,Math.ceil(matches.length/size));
  page = Math.min(pages-1,Math.max(0,page));
  set("archive-count",records ? matches.length + " of " + records.length : "—");
  $("archive-pager").hidden = pages <= 1;
  $("previous").disabled = page === 0;
  $("next").disabled = page+1 >= pages;
  set("archive-page",(page+1)+" / "+pages);
  const rows = matches.slice(page*size,(page+1)*size);
  // Keep focus on unchanged rows when polling.
  const key = JSON.stringify(rows.map(r => [r.id,r.updated,state(r)])) + !!records;
  if (key === lastRender) return;
  lastRender = key;
  if (!rows.length) return set("activity",records ? "No records match this view." : "Archive unavailable.");
  setHTML($("activity"),html`${rows.map(r => html`
    <a class="archive-entry" href="#${r.id}">
      <code>${shortHash(r.id)}</code><span>${utc(r.updated).slice(0,16)}</span>
      <b data-status="${state(r)}">${state(r)}</b>
    </a>`)}`);
}

function details() {
  const id = location.hash.slice(1);
  if (id === "recovery") $("recovery").open = true;
  const row = records?.find(r => r.id === id);
  if (!isHash(id) || !row) {
    if (dialog.open) dialog.close();
    if (records) {
      $("market-warning").hidden = !isHash(id);
      if (isHash(id)) set("market-warning","This ID is outside the current archive. Check the ID and original expiry.");
    }
    return;
  }
  $("market-warning").hidden = true;
  set("detail-title","Previous request to " + row.side + " QBQ");
  set("detail-state",state(row) + " · No deposit. This record cannot be traded.");
  const field = (k,v) => html`<div><dt>${k}</dt><dd>${v}</dd></div>`;
  setHTML($("detail-content"), html`<dl>
    <div><dt>Request ID</dt><dd id="selected-id">${row.id}</dd></div>
    ${field("Original amount", fmtQBQ(row.qbq_qubits)+" QBQ")}
    ${field("Original total",fmtBTC(row.btc_sats)+" BTC")}
    ${field("Created",utc(row.created))}${field("Updated",utc(row.updated))}
    ${field("Expiry",utc(row.expires))}${field("Maker ID",row.maker)}
    ${row.taker ? field("Taker ID",row.taker) : ""}
  </dl>`);
  $("request-proof").href = config.api + "/v1/market/" + id;
  $("proof-row").hidden = false;
  if (!dialog.open) {
    set("copy-result","");
    dialog.showModal();
  }
}
dialog.addEventListener("close", () => {
  if (isHash(location.hash.slice(1))) history.replaceState(null,"",location.pathname+location.search);
  $("detail-content").replaceChildren();
  $("request-proof").removeAttribute("href");
});
$("detail-close").addEventListener("click", () => dialog.close());
async function copyEntry(link) {
  const id = $("selected-id").textContent;
  if (!isHash(id)) return;
  const text = link ? config.sites.com + "/exchange/#" + id : id;
  try {
    await navigator.clipboard.writeText(text);
    if (dialog.open && $("selected-id").textContent === id) set("copy-result", link ? "Link copied." : "ID copied.");
  } catch {
    if (!dialog.open || $("selected-id")?.textContent !== id) return;
    if (link) return set("copy-result", "Copy the link from your address bar.");
    const range = document.createRange();
    range.selectNodeContents($("selected-id"));
    const selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
    set("copy-result", "ID selected. Use your device’s Copy command.");
  }
}
$("copy-market-id").addEventListener("click", () => copyEntry(false));
$("market-link").addEventListener("click", () => copyEntry(true));
window.addEventListener("hashchange",details);
$("request-search").addEventListener("input",()=>{page=0;render();});
for (const button of document.querySelectorAll(".archive-card [data-filter]")) {
  button.addEventListener("click",()=>{
    for(const tab of button.parentNode.querySelectorAll("button")) tab.setAttribute("aria-pressed",String(tab===button));
    filter=button.dataset.filter;
    page=0;
    render();
  });
}
$("previous").addEventListener("click",()=>{ page--; render(); });
$("next").addEventListener("click",()=>{ page++; render(); });

function unavailable() {
  records=null;
  set("market-signal","Unavailable");
  $("market-signal").dataset.mode="offline";
  set("market-time","Retrying every 15 seconds");
  set("market-warning","No recent cancellation archive could be verified. Try refreshing.");
  $("market-warning").hidden=false;
  render();
  details();
}
async function refresh() {
  if (busy) return;
  busy=true;
  $("market-refresh").disabled=true;
  try {
    const result=await get("/v1/market",{maxAge:0});
    const next=result.state==="ok" && readArchive(result.data);
    if (!next || result.data.time<newest) return unavailable();
    newest=result.data.time;
    records=next;
    set("market-signal","Archive online");
    $("market-signal").dataset.mode="online";
    set("market-time",utc(newest));
    render();
    details();
  } catch {
    unavailable();
  } finally {
    busy=false;
    $("market-refresh").disabled=false;
  }
}
$("market-refresh").addEventListener("click",refresh);
document.addEventListener("visibilitychange",()=>{ if(!document.hidden)refresh(); });
setInterval(()=>{ if(!document.hidden)refresh(); },15000);
setInterval(()=>{
  if (records && (now()-newest>=90 || newest>now()+15)) unavailable();
  else if (records && now()>=nextTransition) {
    records = records.filter(r => now() < r.expires + 86400);
    render();
    details();
  }
},1000);
refresh();

// UTC arithmetic avoids DST shifts. This timeline is independent of all signing paths.
const start = document.getElementById("listedAt");
start.value = new Date().toISOString().slice(0, 16);
function timeline() {
  const at = start.valueAsNumber;
  for (const stamp of document.querySelectorAll("time[data-duration]")) {
    if (!Number.isFinite(at) || !start.validity.valid) {
      stamp.textContent = "Choose a valid listing time";
      stamp.removeAttribute("datetime");
      continue;
    }
    const hours = Number(stamp.dataset.duration);
    stamp.dateTime = new Date(at + hours * 3600000).toISOString();
    const delta = stamp.dataset.phase || (hours === 18 ? "Hour 18" : "Day " + hours / 24);
    stamp.textContent = delta + " · " + stamp.dateTime.slice(0, 16).replace("T", " ") + " UTC";
  }
}
start.addEventListener("input", timeline);
timeline();
