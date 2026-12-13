// Display only. The caller verifies final settlements and live funding on both
// chains, supplies canonical identities and removes orphaned evidence on reorg.
// See docs/spec/echange-price.md for the gates and trust assumptions.
const QUBITS = 100_000_000n;
const TICKS = 100_000_000n; // ticks per satoshi
const WEEK = 7 * 86400;
const MAX_AMOUNT = 21_000_000 * 100_000_000;
const identity = value => typeof value === 'string' && /^[!-~]{1,512}$/.test(value);
const amount = value => Number.isSafeInteger(value) && value > 0 && value <= MAX_AMOUNT;
const compare = (a, b) => a < b ? -1 : a > b ? 1 : 0;
const min = (a, b) => a < b ? a : b;
const max = (a, b) => a > b ? a : b;

function median(values) {
  values.sort(compare);
  const middle = Math.floor(values.length / 2);
  return values.length % 2 ? values[middle] : (values[middle - 1] + values[middle]) / 2n;
}

function byMaker(rows) {
  const groups = new Map();
  for (const row of rows) {
    if (!groups.has(row.maker)) groups.set(row.maker, []);
    groups.get(row.maker).push(row);
  }
  return [...groups.values()];
}

function observations(rows, settled, now) {
  const distinct = new Map();
  if (!Array.isArray(rows)) return [];
  for (const row of rows) {
    if (!identity(row?.id) || !identity(row.maker) ||
        !amount(row.qbq_qubits) || !amount(row.btc_sats) || row.btc_sats < 100_000) continue;
    if (settled) {
      if (!identity(row.taker) || row.maker === row.taker ||
          !Number.isSafeInteger(row.at) || row.at < 0 || row.at > now || now - row.at >= WEEK) continue;
    } else if (!['buy', 'sell'].includes(row.side) ||
               !Number.isSafeInteger(row.expires) || row.expires <= now) continue;

    const previous = distinct.get(row.id);
    if (previous === null) continue;
    if (previous) {
      // Conflicting duplicates provide no vote, independent of input order.
      if (previous.maker !== row.maker || previous.qbq_qubits !== row.qbq_qubits ||
          previous.btc_sats !== row.btc_sats || (settled
            ? previous.taker !== row.taker || previous.at !== row.at
            : previous.side !== row.side || previous.expires !== row.expires)) {
        distinct.set(row.id, null);
      }
      continue;
    }
    const volume = BigInt(row.btc_sats);
    const qubits = BigInt(row.qbq_qubits);
    const rate = (volume * QUBITS * TICKS + qubits / 2n) / qubits;
    distinct.set(row.id, { ...row, volume, rate });
  }
  return [...distinct.values()].filter(Boolean);
}

function settlementMedian(groups) {
  const votes = groups.map(group => ({
    rate: median(group.map(trade => trade.rate)),
    volume: group.reduce((sum, trade) => sum + trade.volume, 0n),
  }));
  // Cap across all of a maker's fills together. Splitting one large order
  // cannot give it multiple maker votes or an uncapped share of the weight.
  const cap = 2n * votes.reduce((low, vote) => min(low, vote.volume), votes[0].volume);
  const total = votes.reduce((sum, vote) => sum + min(vote.volume, cap), 0n);
  votes.sort((a, b) => compare(a.rate, b.rate));
  let sum = 0n;
  for (const [index, vote] of votes.entries()) {
    sum += min(vote.volume, cap);
    if (2n * sum === total) return (vote.rate + votes[index + 1].rate) / 2n;
    if (2n * sum > total) return vote.rate;
  }
}

function quoteShift(orders, price) {
  const bids = [], asks = [];
  for (const group of byMaker(orders)) {
    const { side } = group[0];
    if (group.some(order => order.side !== side)) continue;
    const rates = group.map(order => order.rate).filter(rate => rate * 5n >= price * 4n && rate * 5n <= price * 6n);
    if (!rates.length) continue;
    if (side === 'buy') bids.push(rates.reduce(max));
    else asks.push(rates.reduce(min));
  }
  if (bids.length < 3 || asks.length < 3) return null;
  const bid = median(bids), ask = median(asks);
  if (bid > ask || (ask - bid) * 10n > price) return null;
  const limit = price / 100n;
  return max(-limit, min(limit, ((bid + ask) / 2n - price) / 5n));
}

export function referencePrice(trades, offers, nowSeconds) {
  const absent = (reason, count = 0) => ({ satsPerQbq: null, confidence: 0, count, reason });
  if (!Number.isSafeInteger(nowSeconds) || nowSeconds < 0) return absent('Invalid observation time.');
  const settled = observations(trades, true, nowSeconds);
  if (!settled.length) return absent('No qualifying swaps in the past seven days.');

  // Start with equal maker influence, before considering any BTC volume.
  const anchor = median(byMaker(settled).map(group => median(group.map(trade => trade.rate))));
  const clean = settled.filter(({ rate }) => rate * 5n >= anchor * 4n && rate * 5n <= anchor * 6n);
  const count = clean.length;
  const groups = byMaker(clean);
  if (count < 5 || groups.length < 5) return absent('Waiting for five distinct makers to settle swaps.', count);
  const intervals = new Set(clean.map(trade => Math.floor(trade.at / 21600))).size;
  if (intervals < 3) return absent('Waiting for swaps in three six-hour intervals.', count);

  const price = settlementMedian(groups);
  const shift = quoteShift(observations(offers, false, nowSeconds), price);
  const takers = new Set(clean.map(trade => trade.taker)).size;
  const age = nowSeconds - clean.reduce((latest, trade) => Math.max(latest, trade.at), 0);
  const confidence = 5 * Math.min(8, groups.length) + 3 * Math.min(5, takers)
    + 3 * Math.min(5, intervals) + 20 - Math.floor(20 * age / WEEK) + (shift === null ? 0 : 10);
  return {
    satsPerQbq: Number(price + (shift ?? 0n)) / Number(TICKS),
    confidence, count,
    reason: shift === null ? 'Capped median of settled swaps.' : 'Settled swaps with a two-sided quote adjustment.',
  };
}
