import test from 'node:test';
import assert from 'node:assert/strict';
import { referencePrice } from '../ui/price.mjs';

const now = 1_780_000_000;
const bucket = 21600;
const week = 7 * 86400;
const trade = (index, rate = 100, size = 2000) => ({
  id: 'swap-' + index, maker: 'maker-' + index, taker: 'taker-' + index,
  at: now - (index % 3) * bucket, qbq_qubits: size * 100_000_000, btc_sats: rate * size,
});
const trades = [0, 1, 2, 3, 4].map(i => trade(i));
const book = (bid, ask) => [bid, ask].flatMap((price, side) =>
  [0, 1, 2].map(i => ({
    id: 'order-' + side + '-' + i, maker: 'quote-' + side + '-' + i, expires: now + 1,
    side: side ? 'sell' : 'buy', btc_sats: price * 2000, qbq_qubits: 2000 * 100_000_000,
  })));
const price = (fills, quotes = []) => referencePrice(fills, quotes, now);
const absent = result => {
  assert.equal(result.satsPerQbq, null);
  assert.equal(result.confidence, 0);
  assert.ok(result.reason.length);
};

test('offers alone, thin markets and one maker splitting fills cannot set the reference', () => {
  absent(price([], book(100, 100)));
  absent(price(trades.slice(0, 4)));
  absent(price(trades.map(t => ({ ...t, maker: 'sole' }))));
  absent(price(trades.map((t, i) => ({ ...t, at: now - (i % 2) * bucket }))));
  absent(referencePrice(trades, [], NaN));
  const resolved = price(trades);
  assert.equal(resolved.satsPerQbq, 100);
  assert.equal(resolved.count, 5);
  assert.ok(resolved.confidence > 0 && resolved.confidence < 100);
});

test('invalid, expired, future, tiny, self and conflicting records cannot complete quorum', () => {
  for (const invalid of [
    null, { maker: '' }, { id: '' }, { at: now + 1 }, { at: now - week }, { at: 2.5 },
    { taker: trades[0].maker }, { btc_sats: 99_999 }, { btc_sats: Infinity },
    { qbq_qubits: 0 }, { qbq_qubits: 1.1 }, { qbq_qubits: Number.MAX_SAFE_INTEGER },
  ]) {
    absent(price([invalid && { ...trades[0], ...invalid }, ...trades.slice(1)]));
  }
  const inclusive = { ...trade(0, 100, 1000), at: now - week + 1 };
  assert.equal(price([inclusive, ...trades.slice(1)]).satsPerQbq, 100);
  assert.deepEqual(price([...trades, ...trades]), price(trades));
  const conflict = { ...trades[0], maker: 'unknown' };
  absent(price([...trades, conflict]));
  absent(price([conflict, ...trades]));
});

test('one extreme price, huge volume or many small trades from one maker cannot dominate', () => {
  assert.deepEqual(price([...trades, trade(7, 100_000_000, 10)]), price(trades));
  assert.equal(price([...trades, trade(8, 120, 20_000_000)]).satsPerQbq, 100);
  const split = Array.from({ length: 300 }, (_, i) => ({ ...trade(9, 119), id: 'split-' + i }));
  assert.equal(price([...split, ...trades]).satsPerQbq, 100);
  absent(price([...trades.slice(0, 4), trade(4, 121)]));
});

test('the capped volume median is order independent, including an exact tie', () => {
  const fills = [trade(0, 91), trade(1, 93, 4000), trade(2, 97), trade(3, 100), trade(4, 110)];
  // Volumes 182k + 364k vs 194k + 200k + 220k. The third price crosses half.
  assert.equal(price(fills).satsPerQbq, 97);
  const tied = trades.map((t, i) => ({ ...t, qbq_qubits: i < 3 ? 2000e8 : 1600e8 }));
  // 100 and 125 form disjoint clusters. Add one 125 to make three vs three.
  tied.push({ ...trade(5), qbq_qubits: 1600e8 });
  assert.equal(price(tied).satsPerQbq, 112.5);
  assert.deepEqual(price([...tied].reverse()), price(tied));
  const shifted = [trade(0, 90, 4000), trade(1, 95, 4000), trade(2, 100), trade(3, 101), trade(4, 102)];
  assert.equal(price(shifted).satsPerQbq, 95);
});

test('a funded two-sided market has a bounded effect and never compounds', () => {
  const above = book(110, 112), below = book(88, 90);
  assert.equal(price(trades, above).satsPerQbq, 101);
  assert.equal(price(trades, below).satsPerQbq, 99);
  assert.equal(price(trades, book(101, 102)).satsPerQbq, 100.3);
  assert.deepEqual(price(trades, [...above, ...above]), price(trades, above));
  assert.deepEqual(price(trades, [...above].reverse()), price(trades, above));
  assert.ok(price(trades, above).confidence > price(trades).confidence);
});

test('one-sided, stale, thin, crossed, shared, conflicting and wide books are ignored', () => {
  const orders = book(110, 112);
  for (const unsafe of [
    orders.slice(0, 3), orders.slice(1), book(119, 121), book(110, 105), book(100, 115),
    orders.map(o => ({ ...o, expires: now })),
    orders.map(o => ({ ...o, maker: 'same' })),
    orders.map((o, i) => ({ ...o, maker: 'same' + (i % 3) })),
    [{ ...orders[0], btc_sats: 100_000 }, ...orders],
    [{ ...orders[0], btc_sats: 99_999 }, ...orders.slice(1)],
  ]) assert.deepEqual(price(trades, unsafe), price(trades));
});

test('integer arithmetic preserves sub-satoshis and rejects non-integer amount encoding', () => {
  const fraction = trades.map(t => ({ ...t, qbq_qubits: 300_000e8, btc_sats: 100_000 }));
  assert.equal(price(fraction).satsPerQbq, 0.33333333);
  absent(price(trades.map(t => ({ ...t, btc_sats: String(t.btc_sats) }))));
  const many = Array.from({ length: 100 }, (_, i) => ({ ...trade(i), at: now - (i % 20) * bucket }));
  assert.equal(price(many, book(100, 100)).confidence, 100);
  assert.ok(price(trades.map(t => ({ ...t, at: t.at - 4 * 86400 }))).confidence < price(trades).confidence);
});
