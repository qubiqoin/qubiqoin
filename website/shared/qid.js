/* /q-id/: look a name up with GET /v1/name/{name}. The name typed by the visitor is validated
   against the consensus rule before it is sent, and everything the API returns is escaped. */
import { get, resume, whyUnavailable, html, setHTML, bareName, isAddress, fmtInt, qbq } from "./api.js";
import { addressNetwork, drawQidCard } from "./qid-card.js";
import { qrMatrix } from "./qrcode.js";

const form = document.getElementById("qidForm");
const out = document.getElementById("qidOut");
let lookupId = 0;
let currentCard = null;
let exportId = 0;

function showCard() {
  if (!currentCard) return;
  const { name } = currentCard;
  const generation = ++exportId;
  const canvas = out.querySelector("canvas");
  const actions = out.querySelector("[data-card-actions]");
  const status = out.querySelector("[data-card-status]");
  actions.replaceChildren();
  drawQidCard(canvas, currentCard);
  const fileName = name + ".png";
  canvas.toBlob(blob => {
    // A later theme switch may already have redrawn this same canvas.
    if (generation !== exportId || !canvas.isConnected) return;
    if (!blob) { status.textContent = "PNG export is unavailable in this browser."; return; }
    const save = document.createElement("button");
    save.className = "btn btn-primary";
    save.textContent = "Download PNG";
    save.type = "button";
    save.addEventListener("click", () => {
      const link = document.createElement("a");
      link.href = URL.createObjectURL(blob);
      link.download = fileName;
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href), 30000);
    });
    actions.append(save);
    const files = [new File([blob], fileName, {type: "image/png"})];
    if (navigator.canShare?.({files})) {
      const share = document.createElement("button");
      share.className = "btn";
      share.textContent = "Share image";
      share.type = "button";
      share.addEventListener("click", async () => {
        try { await navigator.share({ files, title: name }); }
        catch (e) { if (e.name !== "AbortError") status.textContent = "Sharing failed. Download the image instead."; }
      });
      actions.append(share);
    }
  }, "image/png");
}

const STATE = {
  available: ["Available", "ok", "Nobody has registered this name. It can be registered from the wallet."],
  active: ["Active", "ok", "The name is registered and resolves to its target address."],
  grace: ["In grace", "warn", "The registration has run out and the name no longer resolves. Only its owner can renew it until the grace period ends."],
  expired: ["Expired", "bad", "The registration and its grace period are over. The name does not resolve, and anyone can register it again. The last record is shown."],
  opening_soon: ["Opening soon", "info", "Registration has not opened on this network yet."],
};

function addr(a) { return isAddress(a) ? html`<a class="mono addr" href="/explorer/#/address/${a}">${a}</a>` : html`<span class="mono">${String(a ?? "")}</span>`; }

async function look(text) {
  const id = ++lookupId;
  currentCard = null;
  const name = bareName(text);
  if (!name) {
    setHTML(out, html`<div class="notice warn" role="status"><div><b>That is not a possible name.</b> A name is 3 to 32 characters from <code>a-z</code>, <code>0-9</code> and <code>-</code>. It does not start or end with a hyphen and has no double hyphen. Type it with or without <code>.q</code>.</div></div>`);
    return;
  }
  setHTML(out, html`<div class="state-box" role="status" aria-busy="true"><span class="skel state-skel">Loading</span></div>`);
  resume();       // the visitor asked: the request really goes out, also right after a failure
  const r = await get("/v1/name/" + name);
  if (id !== lookupId) return;
  if (r.state !== "ok") {
    const text2 = r.state === "invalid" || r.state === "not_found"
      ? "The DNA refused this name."
      : whyUnavailable() === "no_answer" ? "The DNA that serves this site did not answer. Try again in a moment."
        : "Pre-launch: the QUBIQOIN Network has not launched, so no name can be looked up yet. On mainnet, Q-ID registration opens at block 1,440.";
    setHTML(out, html`<div class="state-box" role="status"><h3 class="t-h3">${r.state === "invalid" || r.state === "not_found" ? "Name not accepted" : "Network data unavailable"}</h3><p>${text2}</p></div>`);
    return;
  }
  const d = r.data, st = Object.prototype.hasOwnProperty.call(STATE, d.state) ? STATE[d.state] : [String(d.state ?? "Unknown").slice(0, 30), "", ""];
  const live = d.state === "active" || d.state === "grace", last = d.state === "expired";
  const card = d.state === "active" && d.name === name && addressNetwork(d.target);
  setHTML(out, html`<section class="glass qid-result" aria-label="Result for ${name}.q">
    <div class="card-head"><h3 class="t-h3">${name}.q</h3><span class="pill ${st[1]}">${st[0]}</span></div>
    <p>${st[2]}</p>
    ${card ? html`<canvas class="qid-art" aria-label="Payment card for ${name}.q on ${card}"></canvas>
      <div class="btn-row" data-card-actions></div>
      <p class="t-caption" data-card-status role="status">Public snapshot on ${card}. The QR contains only the address. Check the current target in your wallet before paying.</p>` : ""}
    <dl class="kv">
      ${d.owner ? html`<div><dt>${last ? "Last owner" : "Owner"}</dt><dd>${addr(d.owner)}</dd></div>` : ""}
      ${d.target ? html`<div><dt>${last ? "Last target (does not resolve)" : d.state === "grace" ? "Target (does not resolve in grace)" : "Resolves to"}</dt><dd>${addr(d.target)}</dd></div>` : ""}
      ${Number.isSafeInteger(d.registered) ? html`<div><dt>Registered in block</dt><dd>${fmtInt(d.registered)}</dd></div>` : ""}
      ${Number.isSafeInteger(d.expiry) ? html`<div><dt>${live ? "Active until block" : "Was active until block"}</dt><dd>${fmtInt(d.expiry)}</dd></div>` : ""}
      ${Number.isSafeInteger(d.grace_end) ? html`<div><dt>${live ? "Only the owner can renew until block" : "Grace period ended after block"}</dt><dd>${fmtInt(d.grace_end)}</dd></div>` : ""}
      ${typeof d.registrable === "boolean" ? html`<div><dt>Can be registered now</dt><dd>${d.registrable ? "Yes, with a pre-commitment of the required age" : "No"}</dd></div>` : ""}
      ${d.fee_to_register !== undefined && d.fee_to_register !== null ? html`<div><dt>${live ? "Fee to renew" : "Fee to register"}</dt><dd>${qbq(d.fee_to_register)}</dd></div>` : ""}
    </dl>
    <p><a href="/explorer/#/name/${name}">Open ${name}.q in the explorer</a></p></section>`);
  if (card) {
    currentCard = { name: name + ".q", address: d.target, matrix: qrMatrix(d.target) };
    showCard();
  }
}

if (form && out) {
  window.addEventListener("qbq-theme", showCard);
  form.addEventListener("submit", (e) => { e.preventDefault(); look(document.getElementById("qidName").value); });
  const q = new URLSearchParams(location.search).get("name");
  if (q) { document.getElementById("qidName").value = q.slice(0, 40); look(q.slice(0, 40)); }
}
