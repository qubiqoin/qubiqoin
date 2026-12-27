// Display and draft helpers only. Signed amounts always remain integer base units.
export function bitcoinRate(sats, qubits) {
  const n = BigInt(sats), d = BigInt(qubits);
  if (n < 0n || d <= 0n) return "—";
  const scale = 1000000000000n;
  const rounded = (n*scale + d/2n)/d;
  if (n && !rounded) return "<0.000000000001";
  const fraction = (rounded%scale).toString().padStart(12,"0").replace(/0+$/,"").padEnd(8,"0");
  return (n*scale % d ? "≈" : "") + (rounded/scale) + "." + fraction;
}

const validUnits = n => Number.isSafeInteger(n) && n > 0 && n <= 2100000000000000;
const validCents = n => Number.isSafeInteger(n) && n > 0 && n < 100000000000;

export function percentOf(balance, percent) {
  if (!validUnits(balance) || !Number.isInteger(percent) || percent < 1 || percent > 100) return null;
  return Number(BigInt(balance)*BigInt(percent)/100n) || null;
}

export function shareOf(balance, percent) {
  return [30,50,100].includes(percent) ? percentOf(balance, percent) : null;
}

// Convert a user-entered dollar budget once. The caller validates the source
// and age of the quote. Never use formatted dollars to reconstruct a BTC Max.
export function usdToBitcoin(text, cents) {
  if (typeof text !== "string" || text.length > 22 || !validCents(cents)) return null;
  const m = /^(0|[1-9][0-9]{0,15})(?:\.([0-9]{1,2}))?$/.exec(text.trim());
  if (!m) return null;
  const amount = BigInt(m[1])*100n + BigInt((m[2] || "").padEnd(2,"0"));
  const n = Number(amount*100000000n/BigInt(cents));
  return validUnits(n) ? n : null;
}

export function bitcoinToUsd(sats, cents) {
  if (!validUnits(sats) || !validCents(cents)) return "";
  const n = (BigInt(sats)*BigInt(cents)+50000000n)/100000000n;
  return (n/100n).toString()+"."+(n%100n).toString().padStart(2,"0");
}

// A separate request ID, expiry and signature per lot. Assign the indivisible
// remainders to the first lots so neither total grows through rounding.
export function splitLots(q, b, count) {
  if (![1,2,3,4].includes(count) || ![q,b].every(n => Number.isSafeInteger(n) && n <= 2100000000000000)
      || q < count * 100000 || b < count * 2000) return null;
  const part = (n,i) => Math.floor(n/count) + Number(i < n%count);
  return Array.from({length:count}, (_,i) => ({qbq_qubits:part(q,i),btc_sats:part(b,i)}));
}

export function availability(row, feedTime, now = Math.floor(Date.now()/1000)) {
  const end = row?.maker_online_until;
  if (!Number.isSafeInteger(end) || end < 500000000 || !Number.isSafeInteger(feedTime)
      || end > feedTime + 90 || Math.abs(now-feedTime) >= 90) return "Unknown";
  return end > Math.max(feedTime, now) && row.state === "open" && row.expires > now ? "Online" : "Offline";
}
