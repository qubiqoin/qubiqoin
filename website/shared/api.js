/* QUBIQOIN shared data layer for qubiqoin.com and qubiqoin.org.

   Everything the pages know about the network comes through get(), which talks to the REST
   API of one DNA (node) as specified in docs/spec/api.md, and always answers with a typed
   state instead of throwing:

     { state: "ok", data }                    the API answered
     { state: "unavailable", reason }         no answer, a timeout, a 5xx or not JSON
     { state: "not_found", code }             404
     { state: "unsupported", code }           501: this DNA does not keep that index
     { state: "invalid", code }               another 4xx

   The UI starts in "loading" and must leave it: every request has a timeout. There is no
   retry storm: identical requests share one flight, answers are cached for a few seconds,
   a failed path is not asked again for a while, and when the API host itself does not answer
   all requests stop for a growing pause (10 s doubling to 5 min).

   Text from the API is data, never markup. Build HTML only with the `html` tag below, which
   escapes every interpolated value. Amounts are integers in qubit and are formatted with
   BigInt arithmetic; a float never touches an amount. */
import CONFIG from "../config.js";

export const config = CONFIG;

const TIMEOUT_MS = 8000;
const CACHE_MS = 4000;
const PATH_PAUSE_MS = 15000;
const HOST_PAUSE_MIN_MS = 10000;
const HOST_PAUSE_MAX_MS = 300000;

const flights = new Map();
const cache = new Map();
const pathPause = new Map();
let hostFailures = 0;
let hostPauseUntil = 0;

function hostFailed() {
  hostFailures += 1;
  hostPauseUntil = Date.now() + Math.min(HOST_PAUSE_MAX_MS, HOST_PAUSE_MIN_MS * Math.pow(2, hostFailures - 1));
}

async function request(path, timeout) {
  const ctl = new AbortController();
  const timer = setTimeout(() => ctl.abort(), timeout);
  let res;
  try {
    res = await fetch(CONFIG.api + path, { headers: { accept: "application/json" }, signal: ctl.signal, credentials: "omit", cache: "no-store" });
  } catch (e) {
    clearTimeout(timer);
    hostFailed();
    return { state: "unavailable", reason: ctl.signal.aborted ? "timeout" : "network" };
  }
  clearTimeout(timer);
  hostFailures = 0;
  hostPauseUntil = 0;
  let body = null;
  try { body = await res.json(); } catch (e) { body = null; }
  const code = body && body.error && typeof body.error.code === "string" ? body.error.code : "";
  if (res.status === 404) return { state: "not_found", status: 404, code };
  if (res.status === 501) return { state: "unsupported", status: 501, code };
  if (res.status >= 500) return { state: "unavailable", reason: "http", status: res.status };
  if (res.status >= 400) return { state: "invalid", status: res.status, code };
  if (body === null || typeof body !== "object") return { state: "unavailable", reason: "format" };
  return { state: "ok", data: body, at: Date.now() };
}

/* GET a path of the node API ("/v1/info"). Never throws, never hangs. */
export function get(path, opts = {}) {
  const now = Date.now();
  const hit = cache.get(path);
  if (hit && now - hit.at < (opts.maxAge ?? CACHE_MS)) return Promise.resolve(hit.result);
  if (now < hostPauseUntil) return Promise.resolve({ state: "unavailable", reason: "paused" });
  const paused = pathPause.get(path);
  if (paused && now < paused.until) return Promise.resolve(paused.result);
  if (flights.has(path)) return flights.get(path);
  const flight = request(path, opts.timeout ?? TIMEOUT_MS).then((result) => {
    flights.delete(path);
    if (result.state === "ok") { cache.set(path, { at: Date.now(), result }); pathPause.delete(path); }
    else if (result.state === "unavailable") pathPause.set(path, { until: Date.now() + PATH_PAUSE_MS, result });
    return result;
  });
  flights.set(path, flight);
  return flight;
}

/* The visitor asked to try again: forget the pauses, so the next request really goes out. */
export function resume() { hostPauseUntil = 0; pathPause.clear(); }

/* Lists are paginated: { items, next } per the API conventions. Some list answers are bare
   arrays or name their array differently; this accepts each and returns { items, next }. */
export function listOf(data, ...names) {
  if (Array.isArray(data)) return { items: data, next: null };
  if (data && typeof data === "object") {
    for (const k of ["items", ...names]) if (Array.isArray(data[k])) return { items: data[k], next: typeof data.next === "string" ? data.next : null };
  }
  return { items: [], next: null };
}

/* ------------------------------------------------------------------ escaping */

const ENT = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;", "`": "&#96;" };
export function esc(v) { return String(v ?? "").replace(/[&<>"'`]/g, (c) => ENT[c]); }

class Safe { constructor(s) { this.s = s; } toString() { return this.s; } }
/* Marks a string this code wrote itself as markup. Never pass API text to it. */
export function raw(s) { return new Safe(String(s)); }
function part(v) {
  if (v instanceof Safe) return v.s;
  if (Array.isArray(v)) return v.map(part).join("");
  if (v === null || v === undefined || v === false) return "";
  return esc(v);
}
/* html`<td>${value}</td>`: every value is escaped unless it is itself the result of html`` or raw(). */
export function html(strings, ...values) {
  let out = strings[0];
  for (let i = 0; i < values.length; i++) out += part(values[i]) + strings[i + 1];
  return new Safe(out);
}
export function setHTML(el, safe) { if (el) el.innerHTML = safe instanceof Safe ? safe.s : esc(safe); }

/* Validators: what may be put into a link or a request path. Anything else is shown as text only. */
export function isHex(s, len) { return typeof s === "string" && /^[0-9a-f]+$/.test(s) && (len ? s.length === len : s.length <= 256); }
export function isHash(s) { return isHex(s, 64); }
export function isAddress(s) { return typeof s === "string" && /^(qbq|tqbq|dqbq)1[02-9ac-hj-np-z]{20,100}$/.test(s); }
export function isName(s) {
  return typeof s === "string" && s.length >= 3 && s.length <= 32 && /^[a-z0-9]+(-[a-z0-9]+)*$/.test(s);
}
export function bareName(s) { const n = String(s ?? "").trim().toLowerCase().replace(/\.q$/, ""); return isName(n) ? n : null; }
export function isHeight(s) { return typeof s === "string" ? /^\d{1,12}$/.test(s) : Number.isSafeInteger(s) && s >= 0; }

/* ------------------------------------------------------------------ numbers and amounts */

export const QUBIT_PER_QBQ = 100000000n;

/* An exact integer from JSON (number, digit string or bigint), or null. Floats are refused. */
export function toBig(v) {
  if (typeof v === "bigint") return v;
  if (typeof v === "number") return Number.isSafeInteger(v) ? BigInt(v) : null;
  if (typeof v === "string" && /^-?\d{1,40}$/.test(v)) return BigInt(v);
  return null;
}
function group(digits) { return digits.replace(/\B(?=(\d{3})+(?!\d))/g, ","); }
export function fmtInt(v) { const b = toBig(v); return b === null ? "\u2014" : (b < 0n ? "\u2212" : "") + group((b < 0n ? -b : b).toString()); }

/* qubit -> "1,234.5" (QBQ). Truncates, never rounds an amount up. */
export function fmtQBQ(v, opts = {}) {
  const b = toBig(v);
  if (b === null) return "\u2014";
  const neg = b < 0n, a = neg ? -b : b;
  let frac = (a % QUBIT_PER_QBQ).toString().padStart(8, "0").slice(0, opts.maxDecimals ?? 8).replace(/0+$/, "");
  if (frac.length < (opts.minDecimals ?? 0)) frac = frac.padEnd(opts.minDecimals, "0");
  return (neg ? "\u2212" : "") + group((a / QUBIT_PER_QBQ).toString()) + (frac ? "." + frac : "");
}
export function qbq(v, opts) { const s = fmtQBQ(v, opts); return s === "\u2014" ? s : s + " QBQ"; }

/* satoshi -> "0.00012345" (BTC), exact. */
export function fmtBTC(sat) {
  const b = toBig(sat);
  if (b === null || b < 0n) return "\u2014";
  const frac = (b % 100000000n).toString().padStart(8, "0").replace(/0+$/, "");
  return group((b / 100000000n).toString()) + "." + (frac.length < 2 ? frac.padEnd(2, "0") : frac);
}

/* parts per million -> "61.2%" (integer arithmetic). */
export function fmtPpm(v) {
  const b = toBig(v);
  if (b === null) return "\u2014";
  const neg = b < 0n, a = neg ? -b : b;
  const tenths = a / 1000n;
  return (neg ? "\u2212" : "") + (tenths / 10n).toString() + "." + (tenths % 10n).toString() + "%";
}

export function num(v) { const n = Number(v); return Number.isFinite(n) ? n : null; }
export function fmtNum(v, digits = 0) {
  const n = num(v);
  return n === null ? "\u2014" : n.toLocaleString("en-US", { minimumFractionDigits: digits, maximumFractionDigits: digits });
}
export function fmtHashrate(v) {
  const n = num(v);
  if (n === null || n < 0) return "\u2014";
  const units = ["H/s", "kH/s", "MH/s", "GH/s", "TH/s", "PH/s"];
  let x = n, i = 0;
  while (x >= 1000 && i < units.length - 1) { x /= 1000; i += 1; }
  return x.toLocaleString("en-US", { maximumFractionDigits: x >= 100 || i === 0 ? 0 : x >= 10 ? 1 : 2 }) + " " + units[i];
}
/* Difficulty is a u128: a JSON number when small, a digit string when not. */
export function fmtDifficulty(v) {
  const b = toBig(v);
  if (b !== null) return fmtInt(b);
  const n = num(v);
  return n === null ? "\u2014" : n.toLocaleString("en-US", { maximumFractionDigits: 0 });
}
export function fmtBytes(v) {
  const n = num(v);
  if (n === null || n < 0) return "\u2014";
  if (n < 1000) return n + " B";
  if (n < 1e6) return (n / 1e3).toLocaleString("en-US", { maximumFractionDigits: 1 }) + " kB";
  return (n / 1e6).toLocaleString("en-US", { maximumFractionDigits: 2 }) + " MB";
}
export function fmtDuration(secs) {
  const s = num(secs);
  if (s === null || s < 0) return "\u2014";
  if (s < 90) return Math.round(s) + " s";
  if (s < 5400) return Math.round(s / 60) + " min";
  if (s < 172800) return (s / 3600).toLocaleString("en-US", { maximumFractionDigits: 1 }) + " h";
  return (s / 86400).toLocaleString("en-US", { maximumFractionDigits: 1 }) + " days";
}
export function ago(unix, now = Date.now()) {
  const t = num(unix);
  if (t === null || t <= 0) return "\u2014";
  const d = now / 1000 - t;
  return d < 0 ? "just now" : fmtDuration(d) + " ago";
}
export function utc(unix) {
  const t = num(unix);
  if (t === null || t <= 0 || t > 4e10) return "\u2014";
  return new Date(t * 1000).toISOString().replace("T", " ").slice(0, 19) + " UTC";
}
export function shortHash(h) { return typeof h === "string" && h.length > 20 ? h.slice(0, 10) + "\u2026" + h.slice(-8) : String(h ?? ""); }

/* ------------------------------------------------------------------ addresses (consensus spec, section 7) */

const B32 = "qpzry9x8gf2tvdw0s3jn54khce6mua7l";
const BECH32M = 0x2bc830a3;
function polymod(values) {
  const G = [0x3b6a57b2, 0x26508e6d, 0x1ea119fa, 0x3d4233dd, 0x2a1462b3];
  let chk = 1;
  for (const v of values) {
    const top = chk >>> 25;
    chk = ((chk & 0x1ffffff) << 5) ^ v;
    for (let i = 0; i < 5; i++) if ((top >>> i) & 1) chk ^= G[i];
  }
  return chk >>> 0;
}
export function hrpFor(network) { return network === "mainnet" ? "qbq" : network === "testnet" ? "tqbq" : network === "devnet" ? "dqbq" : null; }
/* bech32m(hrp, [0] || convertbits(commitment, 8 -> 5, pad)). Returns null for anything but 32 bytes of hex. */
export function addressOf(commitmentHex, hrp) {
  if (!isHash(commitmentHex) || !hrp) return null;
  const data = [0];
  let acc = 0, bits = 0;
  for (let i = 0; i < 64; i += 2) {
    acc = (acc << 8) | parseInt(commitmentHex.slice(i, i + 2), 16);
    bits += 8;
    while (bits >= 5) { bits -= 5; data.push((acc >>> bits) & 31); }
    acc &= (1 << bits) - 1;
  }
  if (bits > 0) data.push((acc << (5 - bits)) & 31);
  const expand = [];
  for (const c of hrp) expand.push(c.charCodeAt(0) >>> 5);
  expand.push(0);
  for (const c of hrp) expand.push(c.charCodeAt(0) & 31);
  const mod = polymod([...expand, ...data, 0, 0, 0, 0, 0, 0]) ^ BECH32M;
  const check = [];
  for (let i = 0; i < 6; i++) check.push((mod >>> (5 * (5 - i))) & 31);
  return hrp + "1" + [...data, ...check].map((d) => B32[d]).join("");
}

/* DATA payloads are attacker-chosen bytes. Text is offered only when every byte is printable ASCII. */
export function dataText(hex) {
  if (!isHex(hex) || hex.length % 2) return null;
  let out = "";
  for (let i = 0; i < hex.length; i += 2) {
    const c = parseInt(hex.slice(i, i + 2), 16);
    if (c < 0x20 || c > 0x7e) return null;
    out += String.fromCharCode(c);
  }
  return out;
}
