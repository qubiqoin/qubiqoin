// A public, read-only view of the relay's checks. The browser does not
// validate chain inclusion and cannot use these rows to authorize a payment.
const DAY = 86400;
const MAX_UNITS = 2_100_000_000_000_000;
const HEADER = ["version", "network", "pair", "mode", "settlement", "time", "qbq_ready", "btc_ready", "quotes"];
const FIELDS = ["id", "owner", "side", "qbq_qubits", "btc_sats", "txid", "vout", "created", "expires", "unlock", "confirmations", "checked_at"];
const exact = (v, fields) => v !== null && typeof v === "object" && !Array.isArray(v) &&
  Object.keys(v).length === fields.length && fields.every(k => Object.hasOwn(v, k));
const integer = (n, min, max) => Number.isSafeInteger(n) && n >= min && n <= max;
const timestamp = n => integer(n, 500_000_000, 0xffffffff);
const id = s => typeof s === "string" && /^[a-f0-9]{64}$/.test(s) && !/^0+$/.test(s);
const owner = q => q.side === "sell" ? id(q.owner) :
  typeof q.owner === "string" && /^0[23][a-f0-9]{64}$/.test(q.owner);

function compareRate(a, b) {
  // Compare rational prices before any rounding for display.
  const diff = BigInt(a.btc_sats) * BigInt(b.qbq_qubits) - BigInt(b.btc_sats) * BigInt(a.qbq_qubits);
  if (diff === 0n) return a.created - b.created || a.id.localeCompare(b.id);
  return (diff < 0n ? -1 : 1) * (a.side === "sell" ? 1 : -1);
}

export function unitPrice(row) {
  // Both assets have eight fractional digits. Integer division retains
  // sub-satoshi rates per QBQ while the two gross amounts remain exact.
  const denominator = BigInt(row.qbq_qubits);
  const numerator = BigInt(row.btc_sats) * 1_000_000_000_000n;
  const digits = ((numerator + denominator / 2n) / denominator).toString().padStart(13, "0");
  const fraction = digits.slice(-12);
  return (numerator % denominator ? "≈ " : "") + digits.slice(0, -12) + "." +
    fraction.slice(0, 8) + fraction.slice(8).replace(/0+$/, "");
}

// Reject the whole snapshot on any malformed or ambiguous observation.
// In particular, never carry rows across a stale or unavailable observer.
export function readLockedBook(data, now = Math.floor(Date.now() / 1000), newest = 0) {
  if (!timestamp(now) || !exact(data, HEADER) || data.version !== 2 ||
      data.network !== "mainnet" || data.pair !== "QBQ/BTC" || data.mode !== "locked_quotes" ||
      data.settlement !== false || !timestamp(data.time) || data.time < newest ||
      data.time > now + 15 || data.time < now - 30 ||
      typeof data.qbq_ready !== "boolean" || typeof data.btc_ready !== "boolean" ||
      !Array.isArray(data.quotes) || data.quotes.length > 1024) return null;
  const ready = data.qbq_ready && data.btc_ready;
  if (!ready && data.quotes.length) return null;
  const rows = { buy: [], sell: [] };
  const seen = new Set(), outputs = new Set();
  let invalidateAt = data.time + 31;
  for (const q of data.quotes) {
    if (!exact(q, FIELDS) || !id(q.id) || seen.has(q.id) || !id(q.txid) ||
        !["buy", "sell"].includes(q.side) || !owner(q) || !integer(q.vout, 0, 0xfffffffe) ||
        !integer(q.qbq_qubits, 100000, MAX_UNITS) || !integer(q.btc_sats, 2000, MAX_UNITS) ||
        !integer(q.confirmations, 6, 0xffffffff) ||
        ![q.created, q.expires, q.unlock, q.checked_at].every(timestamp) ||
        q.created > q.checked_at || q.checked_at > data.time ||
        q.checked_at < Math.max(now, data.time) - 30 ||
        q.expires <= Math.max(now, data.time) || q.expires - q.created < 600 ||
        q.expires - q.created > 30 * DAY || q.unlock > 4_102_444_800 ||
        q.unlock <= q.expires || (q.side === "sell" && q.unlock < q.created + 49 * DAY)) return null;
    const point = [q.side, q.txid, q.vout].join("/");
    if (outputs.has(point)) return null;
    seen.add(q.id);
    outputs.add(point);
    rows[q.side].push(q);
    invalidateAt = Math.min(invalidateAt, q.expires, q.checked_at + 31);
  }
  return {
    time: data.time, ready, qbqReady: data.qbq_ready, btcReady: data.btc_ready, invalidateAt,
    buy: rows.buy.sort(compareRate), sell: rows.sell.sort(compareRate)
  };
}
