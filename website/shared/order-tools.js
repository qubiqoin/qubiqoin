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

export function shareOf(balance, percent) {
  if (!Number.isSafeInteger(balance) || balance <= 0 || balance > 2100000000000000 ||
      ![30,50,100].includes(percent)) return null;
  return Number(BigInt(balance)*BigInt(percent)/100n) || null;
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
