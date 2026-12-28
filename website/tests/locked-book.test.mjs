import test from "node:test";
import assert from "node:assert/strict";
import { readLockedBook, unitPrice } from "../shared/locked-book.js";

const now = 1_800_000_000;
const day = 86400;
const id = i => i.toString(16).padStart(64, "0");
const bid = {
  id: id(1), txid: id(100), owner: "02" + id(5), vout: 0, side: "buy", qbq_qubits: 100_000_000,
  btc_sats: 2_000, confirmations: 6, checked_at: now,
  created: now - 90, expires: now + 1200, unlock: now + 1201
};
const ask = { ...bid, id: id(2), txid: id(101), owner: id(6), side: "sell", unlock: bid.created + 49 * day };
const data = {
  version: 2, network: "mainnet", pair: "QBQ/BTC", mode: "locked_quotes", settlement: false,
  time: now, qbq_ready: true, btc_ready: true, quotes: [ask, bid]
};
const check = changes => readLockedBook({ ...data, ...changes }, now);
const one = changes => check({ quotes: [{ ...bid, ...changes }] });

test("only fresh locked book snapshots are accepted, independent of the archive", () => {
  const book = check({});
  assert.ok(book.ready);
  assert.deepEqual(book.buy, [bid]);
  assert.deepEqual(book.sell, [ask]);
  assert.equal(book.invalidateAt, now + 31);
  for (const input of [null, false, [], {}, undefined]) assert.equal(readLockedBook(input,now),null);
  for (const key of Object.keys(data)) {
    const payload = { ...data };
    delete payload[key];
    assert.equal(readLockedBook(payload, now), null, key);
  }
  for (const change of [
    { version: 1 }, { mode: "cancel_only" }, { mode: "settled" }, { pair: "BTC/QBQ" },
    { network: "devnet" }, { settlement: true }, { qbq_ready: 1 }, { btc_ready: "true" },
    { orders: [] }, { legacy_requests: [ask] }, { price: 42 }, { quotes: null }
  ]) assert.equal(check(change), null, JSON.stringify(change));
  assert.ok(check({ time: now + 15 }));
  assert.equal(check({ time: now + 16 }), null);
  assert.equal(readLockedBook(data, now + 31), null);
  assert.ok(readLockedBook(data, now + 30));
  assert.equal(readLockedBook(data, now, now + 1), null);
  assert.equal(readLockedBook(data, NaN), null);
});

test("both observers must be ready, and a ready but empty book is distinct", () => {
  for (const [qbq_ready, btc_ready] of [[true, false], [false, true], [false, false]]) {
    const frame = check({ qbq_ready, btc_ready, quotes: [] });
    assert.equal(frame.qbqReady, qbq_ready);
    assert.equal(frame.btcReady, btc_ready);
    assert.equal(frame.ready, false);
    assert.equal(check({ qbq_ready, btc_ready }), null);
  }
  assert.equal(check({ quotes: [] }).ready, true);
});

test("missing, stale, invalid or repeated evidence clears the whole book", () => {
  for (const key of Object.keys(bid)) {
    const row = { ...bid };
    delete row[key];
    assert.equal(check({ quotes: [ask, row] }), null, key);
  }
  for (const change of [
    { txid: id(0) }, { id: id(0) }, { txid: "A".repeat(64) }, { id: "<b>" },
    { vout: -1 }, { vout: 0xffffffff }, { vout: "0" }, { side: "Buy" },
    { confirmations: 5 }, { confirmations: 7.1 }, { checked_at: now + 1 }, { checked_at: now - 31 },
    { qbq_qubits: 99999 }, { btc_sats: 1999 }, { btc_sats: 2_100_000_000_000_001 },
    { qbq_qubits: 100000.5 }, { funded: true }, { signature: "client assertion" }
  ]) assert.equal(one(change), null, JSON.stringify(change));
  assert.equal(one({ checked_at: now - 30 }).invalidateAt, now + 1);
  assert.equal(one({ ...ask, owner: bid.owner }), null);
  assert.equal(one({ owner: ask.owner }), null);
  assert.equal(one({ owner: "04" + id(5) }), null);
  assert.equal(one({ owner: "02" + "A".repeat(64) }), null);
  assert.ok(one({ owner: "03" + id(5) }));
  assert.equal(check({ quotes: [ask, { ...bid, id: ask.id }] }), null);
  assert.equal(check({ quotes: [bid, { ...bid, id: id(3) }] }), null);
  assert.ok(check({ quotes: [bid, { ...bid, id: id(3), vout: 1 }] }));
});

test("lock thresholds are distinct from quote expiry", () => {
  assert.ok(one({ expires: bid.created + 30 * day, unlock: bid.created + 30 * day + 1 }));
  assert.equal(one({ expires: bid.created + 30 * day + 1, unlock: now + 31 * day }), null);
  assert.equal(one({ created: now + 1 }), null);
  assert.equal(one({ expires: now }), null);
  assert.equal(one({ created: now - 599, expires: now + 1 }).invalidateAt, now + 1);
  assert.equal(one({ created: now - 598, expires: now + 1 }), null);
  assert.ok(one({ unlock: 4_102_444_800 }));
  assert.equal(one({ unlock: 4_102_444_801 }), null);
  assert.equal(one({ unlock: bid.expires }), null);
  assert.equal(one({ ...ask, unlock: ask.unlock - 1 }), null);
  assert.ok(one(ask));
  assert.equal(check({ time: now + 7, quotes: [{ ...ask, expires: now + 7 }] }), null);
});

test("price ordering compares integer ratios without floating point rounding", () => {
  const low = { ...bid, qbq_qubits: 2_100_000_000_000_000, btc_sats: 2_099_999_999_999_999 };
  const lower = { ...low, id: id(3), vout: 1, qbq_qubits: low.qbq_qubits - 1, btc_sats: low.btc_sats - 1 };
  const higher = { ...ask, id: id(4), vout: 2, btc_sats: 2100 };
  const rows = [higher, lower, ask, low];
  const book = check({ quotes: rows });
  assert.deepEqual(book.buy, [low, lower]);
  assert.deepEqual(book.sell, [ask, higher]);
  assert.deepEqual(rows, [higher, lower, ask, low]);
  assert.equal(unitPrice(bid), "0.00002000");
  assert.equal(unitPrice({ ...ask, qbq_qubits: 300_000_000 }), "≈ 0.000006666667");
  assert.equal(unitPrice({ ...bid, qbq_qubits: 2_100_000_000_000_000 }), "≈ 0.000000000001");
  assert.equal(unitPrice({ ...bid, qbq_qubits: 100000, btc_sats: 2_100_000_000_000_000 }), "21000000000.00000000");
});
