// Unit tests of the mining calculator's arithmetic. Run: node --test "website/tests/*.test.mjs"
import test from "node:test";
import assert from "node:assert/strict";
import {
  subsidyAt, eraOf, nextHalvingHeight, issuedAt, estimate, electricity, payoutStages, valueOf, toHashrate,
  poissonQuantile, poissonInterval, TOTAL_ISSUANCE, MAX_SUPPLY, HALVING_INTERVAL, LAST_SUBSIDY_HEIGHT,
} from "../shared/calc.js";

test("emission at the era boundaries of the consensus specification", () => {
  assert.equal(subsidyAt(0), 0, "the genesis block issues nothing");
  assert.equal(subsidyAt(1), 500_000_000, "height 1: 5 QBQ");
  assert.equal(subsidyAt(2_100_000), 500_000_000, "last block of era 0: 5 QBQ");
  assert.equal(subsidyAt(2_100_001), 250_000_000, "first block of era 1: 2.5 QBQ");
  assert.equal(subsidyAt(4_200_000), 250_000_000);
  assert.equal(subsidyAt(4_200_001), 125_000_000);
  assert.equal(subsidyAt(60_900_000), 1, "the last non-zero subsidy is 1 qubit at height 60,900,000");
  assert.equal(subsidyAt(60_900_001), 0, "nothing is issued from height 60,900,001");
  assert.equal(LAST_SUBSIDY_HEIGHT, 60_900_000);
});

test("subsidy is the integer shift 500,000,000 >> era for every era, and 0 from era 64", () => {
  for (let era = 0; era < 70; era++) {
    const h = era * HALVING_INTERVAL + 1;
    const want = era >= 64 ? 0 : Number(500_000_000n >> BigInt(era));
    assert.equal(subsidyAt(h), want, "first block of era " + era);
    assert.equal(subsidyAt(h + HALVING_INTERVAL - 1), want, "last block of era " + era);
    assert.equal(eraOf(h), era);
  }
  assert.equal(subsidyAt(64 * HALVING_INTERVAL + 1), 0);
  assert.equal(subsidyAt(Number.MAX_SAFE_INTEGER), 0);
});

test("subsidy of bad input is 0, never NaN or negative", () => {
  for (const h of [-1, -2_100_000, 1.5, NaN, Infinity, -Infinity, "1", null, undefined, {}, 2 ** 60]) {
    const s = subsidyAt(h);
    assert.equal(s, 0, "subsidyAt(" + String(h) + ")");
  }
  assert.equal(eraOf(0), null);
});

test("total issuance is exactly 20,999,999.727 QBQ and below the nominal cap", () => {
  assert.equal(issuedAt(0), 0n);
  assert.equal(issuedAt(1), 500_000_000n);
  assert.equal(issuedAt(2_100_000), 1_050_000_000_000_000n, "era 0 issues 10,500,000 QBQ");
  assert.equal(issuedAt(2_100_001), 1_050_000_000_000_000n + 250_000_000n);
  assert.equal(issuedAt(60_900_000), 2_099_999_972_700_000n);
  assert.equal(issuedAt(60_900_001), 2_099_999_972_700_000n);
  assert.equal(issuedAt(Number.MAX_SAFE_INTEGER), TOTAL_ISSUANCE);
  assert.equal(TOTAL_ISSUANCE, 2_099_999_972_700_000n);
  assert.ok(TOTAL_ISSUANCE < MAX_SUPPLY);
  assert.equal(issuedAt(-5), 0n);
  assert.equal(issuedAt(NaN), 0n);
});

test("issuedAt agrees with summing subsidyAt block by block across a boundary", () => {
  let sum = issuedAt(2_099_990);
  for (let h = 2_099_991; h <= 2_100_010; h++) { sum += BigInt(subsidyAt(h)); assert.equal(issuedAt(h), sum, "height " + h); }
});

test("next halving height", () => {
  assert.equal(nextHalvingHeight(1), 2_100_001);
  assert.equal(nextHalvingHeight(2_100_000), 2_100_001);
  assert.equal(nextHalvingHeight(2_100_001), 4_200_001);
  assert.equal(nextHalvingHeight(60_900_000), 60_900_001);
  assert.equal(nextHalvingHeight(60_900_001), null, "no halving is left once the subsidy is 0");
  assert.equal(nextHalvingHeight(-3), 2_100_001);
});

function assertSane(e, label) {
  const check = (v, name) => { assert.ok(typeof v === "number" && !Number.isNaN(v) && v >= 0 && Number.isFinite(v), label + ": " + name + " = " + v); };
  check(e.share, "share"); check(e.sharePpm, "sharePpm"); check(e.rewardPerBlock, "rewardPerBlock"); check(e.sharesPerDay, "sharesPerDay");
  assert.ok(e.share <= 1, label + ": share <= 1");
  for (const p of Object.values(e.periods)) {
    if (p === null) continue;
    for (const k of ["expected", "low", "high", "shares", "sharesLow", "sharesHigh", "chanceOfNone"]) check(p[k], k);
    assert.ok(Number.isSafeInteger(p.expected) && Number.isSafeInteger(p.low) && Number.isSafeInteger(p.high), label + ": whole qubit");
    assert.ok(p.low <= p.high, label + ": low <= high");
    assert.ok(p.chanceOfNone <= 1, label + ": probability");
  }
}

test("an ordinary estimate: 1% of the network expects 1% of the issuance", () => {
  const e = estimate({ hashrate: 1e6, networkHashrate: 99e6, height: 1000 });
  assert.equal(e.valid, true);
  assert.ok(Math.abs(e.share - 0.01) < 1e-12);
  assert.equal(e.sharePpm, 10000);
  assert.equal(e.rewardPerBlock, 500_000_000);
  assert.ok(Math.abs(e.sharesPerDay - 460.8) < 1e-9, "32 shares a block, 1440 blocks a day, 1%");
  assert.equal(e.periods.day.expected, 7_200_000_000, "72 QBQ a day");
  assert.equal(e.periods.week.expected, 50_400_000_000);
  assert.equal(e.periods.month.expected, 216_000_000_000);
  assert.ok(e.periods.day.low < e.periods.day.expected && e.periods.day.expected < e.periods.day.high, "the range brackets the expectation");
  assertSane(e, "ordinary");
});

test("includesOwn: the network hashrate already contains the miner", () => {
  const added = estimate({ hashrate: 50, networkHashrate: 50 });
  const within = estimate({ hashrate: 50, networkHashrate: 100, includesOwn: true });
  assert.equal(added.share, 0.5);
  assert.equal(within.share, 0.5);
  const more = estimate({ hashrate: 500, networkHashrate: 100, includesOwn: true });
  assert.equal(more.share, 1, "a share can not exceed the whole network");
});

test("fees and the live subsidy are used when given", () => {
  const e = estimate({ hashrate: 1, networkHashrate: 1, subsidy: 250_000_000, feesPerBlock: 1_000_000 });
  assert.equal(e.rewardPerBlock, 251_000_000);
  assert.equal(e.periods.day.expected, Math.floor(0.5 * 1440 * 251_000_000));
  const late = estimate({ hashrate: 1, networkHashrate: 1, height: 60_900_001 });
  assert.equal(late.rewardPerBlock, 0);
  assert.equal(late.periods.day.expected, 0);
  assertSane(late, "after the last subsidy");
});

test("zero inputs give an invalid result, not a number", () => {
  for (const input of [{}, { hashrate: 0, networkHashrate: 1e6 }, { hashrate: 1e6, networkHashrate: 0 }, { hashrate: 0, networkHashrate: 0 }]) {
    const e = estimate(input);
    assert.equal(e.valid, false);
    assert.equal(e.share, 0);
    assert.equal(e.periods.day, null);
    assertSane(e, "zero " + JSON.stringify(input));
  }
  assert.equal(estimate({ hashrate: 0, networkHashrate: 5 }).reason, "no_hashrate");
  assert.equal(estimate({ hashrate: 5, networkHashrate: 0 }).reason, "no_network_hashrate");
});

test("huge, negative and malformed inputs never give a negative, NaN or infinite result", () => {
  const odd = [0, 1, 1e-9, 1e30, 1e300, Number.MAX_VALUE, Infinity, -1, -Infinity, NaN, "12", "abc", "", null, undefined, 2n ** 80n, {}, []];
  for (const hashrate of odd) {
    for (const networkHashrate of odd) {
      for (const extra of [{}, { height: 2 ** 53 - 1 }, { subsidy: 1e300, feesPerBlock: Infinity }, { subsidy: -5, feesPerBlock: NaN, coverage: 7 }, { height: -1, includesOwn: true }]) {
        const e = estimate({ hashrate, networkHashrate, ...extra });
        assertSane(e, "estimate(" + String(hashrate) + ", " + String(networkHashrate) + ")");
      }
    }
  }
});

test("a tiny miner: the range starts at zero and says how likely nothing is", () => {
  const e = estimate({ hashrate: 1, networkHashrate: 1e9 });
  assert.equal(e.valid, true);
  assert.equal(e.periods.day.low, 0);
  assert.equal(e.periods.day.sharesLow, 0);
  assert.ok(e.periods.day.chanceOfNone > 0.99);
  assert.ok(e.periods.month.chanceOfNone < e.periods.day.chanceOfNone);
  assertSane(e, "tiny");
});

test("Poisson quantiles", () => {
  assert.equal(poissonQuantile(0, 0.95), 0);
  assert.equal(poissonQuantile(1, 0.5), 1, "P(N<=0)=0.368, P(N<=1)=0.736");
  assert.equal(poissonQuantile(1, 0.95), 3, "P(N<=2)=0.920, P(N<=3)=0.981");
  assert.equal(poissonQuantile(10, 0.05), 5, "P(N<=4)=0.029, P(N<=5)=0.067");
  assert.equal(poissonQuantile(10, 0.95), 15, "P(N<=14)=0.917, P(N<=15)=0.951");
  const big = poissonInterval(1e6, 0.9);
  assert.ok(Math.abs(big.low - (1e6 - 1645)) <= 2 && Math.abs(big.high - (1e6 + 1645)) <= 2, "normal approximation: 1.645 standard deviations");
  // the exact and the approximate branch meet without a jump
  const a = poissonInterval(500, 0.9), b = poissonInterval(500.0001, 0.9);
  assert.ok(Math.abs(a.low - b.low) <= 2 && Math.abs(a.high - b.high) <= 2);
  for (const l of [0, 1e-12, 0.3, 2, 50, 499, 501, 1e9, 1e18, Infinity, -4, NaN]) {
    const r = poissonInterval(l);
    assert.ok(r.low >= 0 && r.high >= r.low && Number.isFinite(r.high), "interval of " + l);
  }
});

test("electricity", () => {
  const e = electricity({ powerW: 300, pricePerKwh: 0.25 });
  assert.ok(Math.abs(e.kwhPerDay - 7.2) < 1e-12);
  assert.ok(Math.abs(e.costPerDay - 1.8) < 1e-12);
  assert.ok(Math.abs(e.costPerWeek - 12.6) < 1e-9);
  assert.ok(Math.abs(e.costPerMonth - 54) < 1e-9);
  for (const input of [{}, { powerW: -1, pricePerKwh: -1 }, { powerW: NaN, pricePerKwh: Infinity }, { powerW: "x" }]) {
    const z = electricity(input);
    for (const v of Object.values(z)) assert.ok(v >= 0 && Number.isFinite(v));
  }
});

test("payout stages: 360 blocks eligibility, a queue of 64 per block, 100 blocks maturity", () => {
  const s = payoutStages();
  assert.deepEqual(s.map((x) => x.id), ["eligibility", "queue", "maturity"]);
  assert.equal(s[0].blocks, 360); assert.equal(s[0].seconds, 21600);
  assert.equal(s[1].perBlock, 64); assert.equal(s[1].seconds, null, "the queue has no fixed duration");
  assert.equal(s[2].blocks, 100); assert.equal(s[2].seconds, 6000);
  assert.equal(payoutStages({ blockTime: 75 })[0].seconds, 27000);
  assert.equal(payoutStages({ blockTime: -3 })[0].seconds, 21600);
});

test("value of an amount is exact on the BTC side", () => {
  const v = valueOf(7_200_000_000, { satPerQbq: 12_345, btcUsd: 100_000 });
  assert.equal(v.sat, 888_840n, "72 QBQ at 12,345 sat");
  assert.ok(Math.abs(v.usd - 888.84) < 1e-9);
  assert.equal(valueOf(1, { satPerQbq: 1 }).sat, 0n, "truncated, never rounded up");
  assert.equal(valueOf(100_000_000, { satPerQbq: 12_345 }).usd, null, "no dollar value without a BTC/USD rate");
  assert.deepEqual(valueOf(0, { satPerQbq: 5 }), { sat: null, usd: null });
  assert.deepEqual(valueOf(5, {}), { sat: null, usd: null });
  assert.deepEqual(valueOf(1.5, { satPerQbq: 5 }), { sat: null, usd: null });
});

test("hashrate units", () => {
  assert.equal(toHashrate("1.5", "MH/s"), 1_500_000);
  assert.equal(toHashrate("1,250", "kH/s"), 1_250_000);
  assert.equal(toHashrate(2, "GH/s"), 2e9);
  assert.equal(toHashrate("x", "MH/s"), 0);
  assert.equal(toHashrate(-1, "H/s"), 0);
});
