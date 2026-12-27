import { fmtQBQ } from "./api.js";

// Optional display-only estimate delivered with the market feed. Do not
// contact providers, propagate data into signed terms or extend quote life.
export function readFx(raw, time = Math.floor(Date.now() / 1000)) {
  if (raw?.version !== 1 || raw.pair !== "BTC/USD" ||
      !Number.isSafeInteger(raw.cents) || raw.cents < 1 || raw.cents >= 100000000000 ||
      !Number.isSafeInteger(raw.at) || raw.at < 1 || raw.at > time || time - raw.at >= 120 ||
      !Array.isArray(raw.sources) || raw.sources.length < 2 || raw.sources.length > 3 ||
      new Set(raw.sources).size !== raw.sources.length ||
      !raw.sources.every(source => ["bitstamp", "kraken", "gemini"].includes(source))) return null;
  return raw;
}
export function dollarEstimate(value, sats, denominator = null) {
  if (!value || denominator === 0n) return "—";
  // One round-half-up operation at cents for totals or eight decimals
  // for prices. Do not display a positive value as a zero-dollar trade.
  const total = denominator === null;
  const n = sats * BigInt(value.cents) * 1000000n;
  const step = total ? 1000000n : 1n, d = step * (denominator ?? 100000000n);
  const rounded = (n + d/2n) / d * step;
  if (n && !rounded) return total ? "<$0.01" : "<$0.00000001";
  return "$" + fmtQBQ(rounded, {minDecimals:2});
}
export const rawAmount = n => fmtQBQ(n).replaceAll(",", "");

export function targetAmount(input) {
  if (!/^(?:[0-9]{1,8}(?:\.[0-9]{0,8})?|\.[0-9]{1,8})$/.test(input)) return null;
  const [whole, fraction = ""] = input.split(".");
  const n = BigInt(whole || "0") * 100000000n + BigInt(fraction.padEnd(8, "0"));
  return n > 0n && n <= 2100000000000000n ? n : null;
}

// Restrict the clipboard grammar to four fields and whole-unit precision.
export function unsignedDraft(side, quantity, bitcoin, hours) {
  const amount = targetAmount(quantity), sats = targetAmount(bitcoin);
  if (!amount || !sats || amount < 100000n || sats < 2000n ||
      !["1","6","12","24","72","168","336","720"].includes(hours) || !["buy","sell"].includes(side)) return null;
  return {amount, sats, text:"QBQ/BTC " + side + " " + rawAmount(amount) + " QBQ for " + rawAmount(sats) + " BTC " + hours + "h"};
}

export function requestedTotal(side, qty, row) {
  if (!qty || !row?.amount || !row.sats || !["buy","sell"].includes(side) || side === row.side) return null;
  const total = (row.sats * qty + (side === "sell" ? row.amount - 1n : 0n)) / row.amount;
  return total < 2000n || total > 2100000000000000n ? null : total;
}

// An eight-decimal USD input is a maximum, so always round down to satoshis.
export function usdSats(dollars, rate) {
  const n = targetAmount(dollars);
  if (!n || !rate) return null;
  const result = n * 100n / BigInt(rate.cents);
  return result > 0n && result <= 2100000000000000n ? result : null;
}

export function usdMax(sats, rate) {
  if (!rate) return "";
  const input = rawAmount((sats * BigInt(rate.cents) + 99n) / 100n);
  return usdSats(input, rate) === sats ? input : "";
}
