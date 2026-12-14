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

test('a public request or match cannot contribute a settlement or quote, even with an activity time', () => {
  const requests = book(110, 112).map((order, i) => ({
    ...order, taker: 'match-' + i, state: 'matched', updated: now, at: now - (i % 3) * bucket,
  }));
  absent(price(requests, requests));
  assert.deepEqual(price(trades, requests), price(trades));
  absent(price(trades.map(t => ({ ...t, network: 'mainnet' }))));
  absent(price(trades.map(t => ({ ...t, expires: now + 60 }))));
});

test('reused takers, reversed roles, indirect links and reused BTC keys share one vote', () => {
  absent(price(trades.map(t => ({ ...t, taker: 'common' }))));
  absent(price(trades.map((t, i) => ({ ...t, taker: trades[(i + 1) % 5].maker }))));
  const linked = Array.from({length: 7}, (_, i) => trade(i));
  for (let i = 1; i <= 3; i++) linked[i].maker = linked[i - 1].taker;
  absent(price(linked));
  const btc = trades.map((t, i) => ({ ...t, seller_btc: 'seller-' + i, buyer_btc: 'buyer-' + i }));
  assert.deepEqual(price(btc), price(trades));
  btc[1].seller_btc = btc[0].buyer_btc;
  absent(price(btc));
  // Filtering a very expensive bridge must not restore independent votes.
  const bridge = { ...trade(9, 999), maker: trades[1].taker, taker: trades[2].maker };
  absent(price([...trades, bridge]));
});

test('splitting 540,000 sats into five pieces cannot shift the group vote or refresh activity', () => {
  const base = [trade(0, 98), trade(1, 99), trade(2, 100, 12000), trade(3, 101), trade(4, 102)];
  const piece = { ...trade(2, 108, 1000), id: 'extra', at: now - 7 * bucket };
  const whole = { ...piece, btc_sats: 540000, qbq_qubits: 5000e8 };
  const parts = Array.from({length: 5}, (_, i) => ({ ...piece, id: 'piece-' + i }));
  const combined = price([...base, whole]);
  const split = price([...base, ...parts]);
  assert.equal(combined.satsPerQbq, 100);
  assert.equal(split.count, 10);
  assert.deepEqual({ ...split, count: 6 }, combined);
  assert.deepEqual(price([...parts, ...base].reverse()), split);
  const thin = trades.map((t, i) => ({ ...t, at: now - (i % 2) * bucket }));
  absent(price([...thin, piece]));
  // The earlier of two observations wins a time tie. No invented middle interval.
  const equal = { ...thin[2], at: now - 2 * bucket, id: 'tie' };
  assert.equal(price([...thin, equal]).satsPerQbq, 100);
  const old = trades.map(t => ({ ...t, at: t.at - 10 * bucket }));
  assert.equal(price([...old, { ...piece, at: now }]).confidence, price(old).confidence);
});

test('tight markets reject coordinated high-volume tails and keep the inclusive ten percent boundary', () => {
  for (const rate of [81, 119]) {
    const tail = [5, 6, 7].map(i => trade(i, rate, 1_000_000));
    assert.deepEqual(price([...trades, ...tail]), price(trades));
    assert.deepEqual(price([...tail.reverse(), ...trades]), price(trades));
  }
  for (const rate of [90, 110]) {
    assert.equal(price([...trades.slice(0, 4), trade(4, rate)]).count, 5);
    // Capped weight 3 × 400k still exceeds 5 × 200k. An exact majority wins.
    const edge = [5, 6, 7].map(i => trade(i, rate, 1_000_000));
    const result = price([...trades, ...edge]);
    assert.equal(result.count, 8);
    assert.equal(result.satsPerQbq, 100);
    assert.deepEqual(price([...edge, ...trades].reverse()), result);
  }
});

test('linked quote counterparties and self-quoting settlement groups cannot supply book depth', () => {
  const orders = book(110, 112).map((o, i) => ({ ...o, taker: 'other-' + i }));
  assert.equal(price(trades, orders).satsPerQbq, 101);
  for (const replacement of [
    { taker: orders[1].taker }, { maker: orders[3].taker }, { taker: orders[0].maker },
    { maker: trades[2].taker }, { taker: trades[3].maker }, { id: trades[4].id },
  ]) {
    const mixed = [{ ...orders[0], ...replacement }, ...orders.slice(1)];
    assert.deepEqual(price(trades, mixed), price(trades));
  }
  const conflict = { ...orders[0], taker: 'revised' };
  assert.deepEqual(price(trades, [...orders, conflict]), price(trades));
});

test('visual guide fixture at 17:00 UTC gives 100,000 before quotes and 101,000 with 79 coverage', () => {
  const hour = 3600, start = 20000 * 86400, at = start + 17 * hour;
  const fills = [1, 4, 8, 12, 16].map((h, i) => ({
    ...trade(i, 98000 + i * 1000, 2), at: start + h * hour,
  }));
  const orders = book(104000, 108000).map((row, i) => ({
    ...row, expires: at + hour, qbq_qubits: 100_000_000,
    btc_sats: [103000, 104000, 105000, 107000, 108000, 109000][i],
  }));
  const base = referencePrice(fills, [], at);
  const adjusted = referencePrice(fills, orders, at);
  assert.equal(base.satsPerQbq, 100000);
  assert.equal(base.confidence, 69);
  assert.equal(adjusted.satsPerQbq, 101000);
  assert.equal(adjusted.confidence, 79);
  assert.equal(adjusted.count, 5);
});
