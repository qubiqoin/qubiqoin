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

// One vote for all fills linked by a participant in either role. Follow
// indirect links too (A-B, B-C, C-D), including reused Bitcoin keys.
function independentGroups(rows) {
  const byKey = new Map();
  for (const row of rows) {
    for (const key of row.keys) {
      if (!byKey.has(key)) byKey.set(key, []);
      byKey.get(key).push(row);
    }
  }
  const groups = [], seen = new Set();
  for (const row of rows) {
    if (seen.has(row)) continue;
    const group = [row];
    seen.add(row);
    for (const member of group) {
      for (const key of member.keys) {
        for (const peer of byKey.get(key) ?? []) {
          if (seen.has(peer)) continue;
          seen.add(peer);
          group.push(peer);
        }
        byKey.delete(key);
      }
    }
    groups.push(group);
  }
  return groups;
}

function observations(rows, settled, now) {
  const distinct = new Map();
  if (!Array.isArray(rows)) return [];
  for (const row of rows) {
    if (!identity(row?.id) || !identity(row.maker) ||
        !amount(row.qbq_qubits) || !amount(row.btc_sats) || row.btc_sats < 100_000) continue;
    // Public board requests and activity are never private settlement evidence.
    if (row.updated !== undefined || row.state !== undefined || row.network === 'mainnet') continue;
    const keys = [row.maker];
    if (settled || row.taker !== undefined) {
      if (!identity(row.taker) || row.maker === row.taker) continue;
      keys.push(row.taker);
    }
    if (row.buyer_btc !== undefined || row.seller_btc !== undefined) {
      if (!identity(row.buyer_btc) || !identity(row.seller_btc) || row.buyer_btc === row.seller_btc) continue;
      keys.push(row.buyer_btc, row.seller_btc);
    }
    if (settled) {
      if (row.expires !== undefined ||
          !Number.isSafeInteger(row.at) || row.at < 0 || row.at > now || now - row.at >= WEEK) continue;
    } else if (!['buy', 'sell'].includes(row.side) ||
               !Number.isSafeInteger(row.expires) || row.expires <= now) continue;

    const previous = distinct.get(row.id);
    if (previous === null) continue;
    if (previous) {
      // Conflicting duplicates provide no vote, independent of input order.
      if (previous.keys.length !== keys.length || previous.keys.some((key, i) => key !== keys[i]) ||
          previous.qbq_qubits !== row.qbq_qubits ||
          previous.btc_sats !== row.btc_sats || (settled
            ? previous.at !== row.at
            : previous.side !== row.side || previous.expires !== row.expires)) {
        distinct.set(row.id, null);
      }
      continue;
    }
    const volume = BigInt(row.btc_sats);
    const qubits = BigInt(row.qbq_qubits);
    const rate = (volume * QUBITS * TICKS + qubits / 2n) / qubits;
    distinct.set(row.id, { ...row, keys, volume, rate });
  }
  return [...distinct.values()].filter(Boolean);
}

// Use BTC weight within a group so splitting a transfer into many identical
// pieces cannot move its center. A time tie always uses an observed, earlier
// timestamp rather than synthesizing a bucket in between two actual fills.
function weightedMedian(rows, key, cap = null) {
  const weight = row => cap === null ? row.volume : min(row.volume, cap);
  const total = rows.reduce((sum, row) => sum + weight(row), 0n);
  rows.sort((a, b) => compare(a[key], b[key]));
  let sum = 0n;
  for (const [index, row] of rows.entries()) {
    sum += weight(row);
    if (2n * sum === total && key === 'rate') return (row.rate + rows[index + 1].rate) / 2n;
    if (2n * sum >= total) return row[key];
  }
}

function quoteShift(orders, price, settled) {
  const used = new Set(settled.flatMap(row => row.keys));
  const ids = new Set(settled.map(row => row.id));
  const bids = [], asks = [];
  for (const group of independentGroups(orders)) {
    const { side } = group[0];
    if (group.some(order => order.side !== side || ids.has(order.id) ||
        order.keys.some(key => used.has(key)))) continue;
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

  const groups = independentGroups(settled);
  const centers = groups.map(group => weightedMedian(group, 'rate'));
  const anchor = median(centers);
  // A tight cluster should not let a few enormous fills just inside ±20%
  // reset the price. Four median absolute deviations, bounded to 10–20%.
  const mad = median(centers.map(rate => max(rate - anchor, anchor - rate)));
  const radius = min(anchor / 5n, max(anchor / 10n, 4n * mad));
  const votes = [];
  let count = 0;
  for (const group of groups) {
    // Never separate linked identities just because the linking fill was an outlier.
    const clean = group.filter(({ rate }) => rate >= anchor - radius && rate <= anchor + radius);
    if (!clean.length) continue;
    count += clean.length;
    votes.push({
      rate: weightedMedian(clean, 'rate'),
      at: weightedMedian(clean, 'at'),
      volume: clean.reduce((sum, trade) => sum + trade.volume, 0n),
    });
  }
  if (votes.length < 5) return absent('Waiting for five independent groups of swap participants.', count);
  const intervals = new Set(votes.map(vote => Math.floor(vote.at / 21600))).size;
  if (intervals < 3) return absent('Waiting for independent swaps in three six-hour intervals.', count);

  const cap = 2n * votes.reduce((low, vote) => min(low, vote.volume), votes[0].volume);
  // Even capped volume could give three large groups more weight than five
  // smaller groups at one identical rate. Preserve a strict exact majority.
  const center = median(votes.map(vote => vote.rate));
  const majority = votes.filter(vote => vote.rate === center).length * 2 > votes.length;
  const price = majority ? center : weightedMedian(votes, 'rate', cap);
  const shift = quoteShift(observations(offers, false, nowSeconds), price, settled);
  const age = nowSeconds - votes.reduce((latest, vote) => Math.max(latest, vote.at), 0);
  const confidence = 5 * Math.min(8, votes.length) + 3 * Math.min(5, votes.length)
    + 3 * Math.min(5, intervals) + 20 - Math.floor(20 * age / WEEK) + (shift === null ? 0 : 10);
  return {
    satsPerQbq: Number(price + (shift ?? 0n)) / Number(TICKS),
    confidence, count,
    reason: shift !== null ? 'Settled swaps with a two-sided quote adjustment.' :
      majority ? 'A majority of independent swap groups agree on this rate.' : 'Capped median of settled swaps.',
  };
}
