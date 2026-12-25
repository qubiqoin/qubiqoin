import test from "node:test";
import assert from "node:assert/strict";
import {
  MAX_UNITS as MAX, MAX_ROWS, atRequestRate, readFx, usd, usdLimit, usdBudget, unitUsd, unitSats, btc, plan,
} from "../ui/market-math.mjs";

const now = 1_800_000_000;
const fx = { version: 1, pair: "BTC/USD", cents: 6_400_000, at: now, sources: ["bitstamp", "gemini"] };
const make = (id, qbq_qubits, btc_sats, side = "sell") => ({
  id: String(id), side, maker: "seller" + id, taker: null, state: "open", created: now - 2,
  expires: now + 800, qbq_qubits, btc_sats,
});

test("A USD budget never exceeds its cap and Max keeps all eight BTC decimals", () => {
  assert.equal(usdLimit("64.00", fx), 100000);
  assert.equal(usdLimit("0.00063999", fx), null);
  assert.equal(usdLimit("0.00064000", fx), 1);
  assert.equal(usdLimit("100", null), null);
  for (const bad of ["1e3", "$123", "-1", "1,000", "2.000000009", "0", "00.4"]) assert.equal(usdLimit(bad, fx), null);
  for (const cents of [12_345, 5_121_923, 9_579_234, 10_000_000]) {
    const market = { ...fx, cents };
    for (const amount of [1, 1999, 2100, 99999999, MAX]) {
      assert.equal(usdLimit(usdBudget(amount, market), market), amount);
    }
  }
});

test("FX requires a fresh positive BTC/USD quote with two or three distinct recognized sources", () => {
  assert.equal(readFx(fx, now), fx);
  const all = { ...fx, sources: ["bitstamp", "kraken", "gemini"] };
  assert.equal(readFx(all, now + 119), all);
  for (const time of [NaN, -1, now - 1, now + 120, now + 121, now + 0.1]) {
    assert.equal(readFx(fx, time), null);
  }
  for (const sources of [null, "kraken", [], ["gemini"], ["gemini", "gemini"], ["kraken", "coinbase"],
    ["bitstamp", "GEMINI"], ["kraken", , "gemini"], ["bitstamp", "kraken", "gemini", "gemini"]]) {
    assert.equal(readFx({ ...fx, sources }, now), null);
  }
  for (const field of ["cents", "at"]) {
    for (const value of [null, "1", 0, -1, 0.1, Infinity, NaN, Number.MAX_SAFE_INTEGER + 1]) {
      assert.equal(readFx({ ...fx, [field]: value }, now), null);
    }
  }
  for (const raw of [null, [], {}, { ...fx, version: "1" }, { ...fx, pair: "USD/BTC" }]) {
    assert.equal(readFx(raw, now), null);
  }
});

test("Integer conversion rounds once and never loses a satoshi to a floating-point ratio", () => {
  assert.equal(btc(0), "0");
  assert.equal(btc(1), "0.00000001");
  assert.equal(btc(123_450_000), "1.2345");
  assert.equal(btc(MAX - 1), "20999999.99999999");
  assert.equal(btc(2 * MAX), "42000000");
  assert.equal(btc(Number.MAX_SAFE_INTEGER), "90071992.54740991");
  assert.equal(usd(0, fx), "$0.00");
  assert.equal(usd(1, fx), "<$0.01");
  assert.equal(usd(1_929_000, fx), "$1,234.56");
  assert.equal(usd(1, { ...fx, cents: 49_999_999 }), "<$0.01");
  assert.equal(usd(1, { ...fx, cents: 50_000_000 }), "$0.01");
  assert.equal(usd(MAX, { ...fx, cents: Number.MAX_SAFE_INTEGER }), "$1,891,511,843,495,608,110,000.00");
  const row = make(1, 100_000_000, 10_000);
  assert.equal(unitUsd(row, fx), "$6.40");
  assert.equal(unitSats(row), "10,000");
  assert.equal(unitSats(make(2, 100_000, MAX - 1)), "2,099,999,999,999,999,000");
  assert.equal(unitSats(make(3, MAX, 2000)), "0.00009524");
  assert.equal(unitUsd(make(4, MAX, 2000), fx), "$0.00000006");
  assert.equal(unitUsd(make(5, MAX, 2000), { ...fx, cents: 1 }), "<$0.00000001");
  assert.equal(unitUsd(make(6, 300_000_000, 20_000), fx), "$4.26666667");
  assert.equal(unitUsd(make(6, 300_000_000, 20_000), fx, true), "$4.27");
  assert.equal(unitSats(make(6, 300_000_000, 20_000), true), "6,666.67");
  assert.equal(usd(MAX + 1, fx), "—");
  for (const bad of [undefined, null, Number.MAX_SAFE_INTEGER + 1, -1, "1", NaN, Infinity, 0.1]) {
    assert.equal(btc(bad), "—");
    assert.equal(usd(bad, fx), "—");
    assert.equal(unitUsd({ ...row, qbq_qubits: bad }, fx), "—");
    assert.equal(unitSats({ ...row, btc_sats: bad }), "—");
  }
  assert.equal(usd(10, readFx(fx, now + 120)), "—");
  assert.equal(unitUsd(row, null), "—");
  assert.equal(unitSats({ ...row, qbq_qubits: 0 }), "—");
});

test("A better priced exact bundle beats an exact single, then fewer signatures break a tie", () => {
  const a = make(1, 200_000, 3000), b = make(2, 300_000, 3000), single = make(3, 500_000, 7000);
  const buy = rows => plan(rows, null, "buy", "QBQ", 500_000, now);
  assert.deepEqual(buy([a, single, b]).items, [b, a]);
  single.btc_sats = 6000;
  assert.deepEqual(buy([a, b, single]).items, [single]);
  single.side = a.side = b.side = "buy";
  single.btc_sats = 5000;
  assert.deepEqual(plan([a, b, single], null, "sell", "QBQ", 500_000, now).items, [a, b]);
  assert.deepEqual(plan([a, b, single], null, "sell", "BTC", 6000, now).items, [a, b]);
});

test("Open book, nearest larger request, rate preview and actual maximum are distinct", () => {
  const a = make(1, 200_000, 2000), b = make(2, 300_000, 4000), c = make(3, 400_000, 6000);
  const d = make(4, 500_000, 15_000), e = make(5, 500_000, 10_000);
  const rows = [a, b, d, c, e, { ...d, id: "own", maker: "me" }, { ...d, id: "done", state: "matched" },
    { ...d, id: "old", expires: now }, { ...d, id: "bid", side: "buy" }];
  const preview = plan(rows, "me", "buy", "QBQ", null, now);
  assert.deepEqual(preview, { total: 900_000, other: 12_000, items: [a,b,c],
    available: 1_900_000, maxAvailable: 1_400_000, closest: null, exact: false });
  const limited = plan(rows, "me", "buy", "QBQ", 420_000, now);
  assert.deepEqual(limited.items, [c]);
  assert.equal(limited.closest, e);
  assert.equal(limited.maxAvailable, preview.maxAvailable);
  assert.equal(plan([], null, "buy", "BTC", null, now).maxAvailable, 0);
});

test("A countervalue cap can force the third request below the quantity ceiling", () => {
  const m = MAX / 10;
  const rows = [make(1, 5*m, 3*m), make(2, 3*m, 4*m), make(3, 2*m, 8*m), make(4, m, 3*m)];
  const result = plan(rows, null, "buy", "QBQ", MAX, now);
  assert.deepEqual(result.items, [rows[0], rows[1], rows[3]]);
  assert.equal(result.total, 9*m);
  assert.equal(result.maxAvailable, 9*m);
  assert.equal(result.other, MAX);
  const large = Array.from({ length: 7 }, (_, i) => make(i, MAX, MAX));
  for (const amount of [null, MAX]) {
    const answer = plan(large, null, "buy", "QBQ", amount, now);
    assert.equal(answer.available, null);
    assert.equal(answer.maxAvailable, MAX);
    assert.equal(answer.total, MAX);
    assert.equal(answer.items.length, 1);
  }
});

test("Equal sizes retain a lower rate if better rates would exceed the receipt cap", () => {
  const amounts = [8, 8, 8, 8, 4, 4, 2];
  const rows = amounts.map((p, id) => make(id, 100_000, p * (MAX / 10), "buy"));
  const answer = plan(rows, null, "sell", "QBQ", 300_000, now);
  assert.equal(answer.total, 300_000);
  assert.equal(answer.other, MAX);
  assert.deepEqual(answer.items, rows.slice(4));
  assert.equal(answer.maxAvailable, 300_000);
});

test("Exact integer price ordering separates ratios indistinguishable as Numbers", () => {
  const better = make(2, MAX - 1, MAX - 2);
  const worse = make(1, MAX, MAX - 1);
  assert.equal(better.btc_sats / better.qbq_qubits, worse.btc_sats / worse.qbq_qubits);
  assert.deepEqual(plan([worse, better], null, "buy", "QBQ", null, now).items, [better]);
});

test("Reject duplicate IDs, invalid values and oversized books before calculating", () => {
  const row = make(1, 100_000, 2000);
  for (const bad of [0, NaN, -1, 0.1, MAX + 1, Number.MAX_SAFE_INTEGER, "500000"]) {
    assert.throws(() => plan([row], null, "buy", "QBQ", bad, now));
    assert.throws(() => plan([{ ...row, btc_sats: bad }], null, "buy", "QBQ", null, now));
  }
  for (const book of [null, [null], [row, row], [{ ...row, qbq_qubits: 99_999 }], [{ ...row, btc_sats: 1999 }]]) {
    assert.throws(() => plan(book, null, "buy", "BTC", null, now));
  }
  for (const [side, unit] of [["bid", "BTC"], ["sell", "USD"]]) {
    assert.throws(() => plan([row], null, side, unit, null, now));
  }
  const rows = Array.from({ length: MAX_ROWS }, (_, i) => make(i, 100_000, 2000));
  const result = plan(rows, null, "buy", "BTC", 6000, now);
  assert.equal(result.total, 6000);
  assert.equal(result.available, MAX_ROWS * 2000);
  assert.equal(new Set(result.items).size, 3);
  assert.throws(() => plan([...rows, make(MAX_ROWS, 100_000, 2000)], null, "buy", "BTC", null, now));
});

test("Both currencies and sides agree with exhaustive selection under both aggregate limits", () => {
  let seed = 126;
  const random = n => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return 1 + Math.floor(seed / 2 ** 32 * n);
  };
  for (const side of ["buy", "sell"]) for (const unit of ["BTC", "QBQ"]) for (let r = 0; r < 300; r++) {
    const count = random(10), step = r % 2 ? MAX / 12 : 100_000;
    const rows = Array.from({ length: count }, (_, i) =>
      make(i, random(12) * step, random(12) * step, side === "buy" ? "sell" : "buy"));
    const q = unit === "QBQ" ? "qbq_qubits" : "btc_sats";
    const p = unit === "BTC" ? "qbq_qubits" : "btc_sats";
    const target = random(r % 2 ? 12 : 36) * step;
    const options = [];
    function enumerate(start, legs, total, other) {
      if (total > MAX || other > MAX) return;
      options.push({ total, other, legs });
      if (legs < 3) for (let i = start; i < rows.length; i++) {
        enumerate(i + 1, legs + 1, total + rows[i][q], other + rows[i][p]);
      }
    }
    enumerate(0, 0, 0, 0);
    const direction = (side === "buy") === (unit === "BTC") ? -1 : 1;
    options.sort((a, b) => b.total - a.total || direction * (a.other - b.other) || a.legs - b.legs);
    const best = options.find(r => r.total <= target);
    const got = plan(rows, null, side, unit, target, now);
    assert.deepEqual([got.total, got.other, got.items.length], [best.total, best.other, best.legs]);
    assert.equal(got.exact, best.total === target);
    assert.equal(got.maxAvailable, options[0].total);
    assert.equal(got.items.length, new Set(got.items).size);
    assert.equal(got.items.reduce((sum, row) => sum + row[q], 0), got.total);
    assert.equal(got.items.reduce((sum, row) => sum + row[p], 0), got.other);
    const preview = plan(rows, null, side, unit, null, now);
    assert.equal(preview.maxAvailable, got.maxAvailable);
    assert.ok(preview.total <= MAX && preview.other <= MAX && preview.items.length <= 3);
  }
});

test("The inline best-rate shortcut preserves the maker's limit across rounding", () => {
  const ask = make(1, 300000000, 5000), bid = { ...ask, side:"buy" };
  assert.equal(atRequestRate("buy", 200000000, ask), 3333);
  assert.equal(atRequestRate("sell", 200000000, bid), 3334);
  assert.equal(atRequestRate("buy", 300000000, ask), 5000);
  assert.equal(atRequestRate("sell", MAX, bid), 35000000000);
  assert.equal(atRequestRate("buy", MAX, make(2, 100000, MAX)), null);
  assert.equal(atRequestRate("sell", 1, ask), null);
  assert.equal(atRequestRate("buy", 0, ask), null);
});
