import test from "node:test";
import assert from "node:assert/strict";
import { estimateInputs, feeFor, MAX_RECIPIENTS, parseSplitList, relativeFee, retainRate, tierName, splitAmounts, waitWords } from "../ui/spend.js";

test("bulk amounts stay exact and support comma, tab and whitespace delimiters", () => {
  const rows = parseSplitList("  first.q, 0.12500001 \r\nsecond.q\t0.00000001\n\nthird.q 2\n");
  assert.deepEqual(rows, [
    { address: "first.q", amount: "0.12500001" },
    { address: "second.q", amount: "0.00000001" },
    { address: "third.q", amount: "2" },
  ]);
});

test("bulk rejects duplicate recipients, excess rows, malformed and imprecise amounts", () => {
  for (const row of ["alpha.q", "ALPHA.q 0.4", "beta.q 0", "beta.q 0.000000001", "beta.q 1e-2",
    "beta.q 0,5", "beta.q, 0.3,0.4", "beta.q 3 qbq", "beta.q +1", "beta.q -1", "beta.q,"]) {
    assert.throws(() => parseSplitList("alpha.q,1\n" + row));
  }
  const list = Array.from({ length: MAX_RECIPIENTS }, (_, i) => "client" + i + ".q 0.02").join("\n");
  assert.equal(parseSplitList(list).length, 1000);
  assert.throws(() => parseSplitList(list + "\nextra.q,0.1"), /1,000/);
  assert.throws(() => parseSplitList("a.q 1"), /two/);
});

test("equal splits account for every qubit, including the remainder at 1,000 recipients", () => {
  const list = Array.from({ length: 1000 }, (_, i) => "recipient" + i + ".q").join("\n");
  const rows = parseSplitList(list, "1.00000001");
  assert.equal(rows.length, 1000);
  assert.equal(rows[0].amount, "0.00100001");
  assert.equal(rows[999].amount, "0.00100000");
  assert.equal(rows.reduce((sum, r) => sum + Number(r.amount.replace(".", "")), 0), 100000001);
  assert.throws(() => splitAmounts("0.00000001", 2));
  assert.throws(() => splitAmounts("99999999.99999999", 2));
  assert.throws(() => splitAmounts("2", 1001));
});

test("the next send excludes missing, reserved or depth-limited parent outputs", () => {
  const opts = { dust_floor: 1, input_bytes: 37156, output_bytes: 41 };
  const pending = { confirmed: false, outpoint: "parent:1", value: 500000, spendable: false };
  assert.equal(estimateInputs(opts, [pending], 200000, 1250).enough, false);
  assert.equal(estimateInputs(opts, [{ ...pending, spendable: true }], 200000, 1250).enough, true);
  assert.equal(feeFor(78203, 1250), 97754);
});

test("the fee display counts bytes, separate inputs and change exactly", () => {
  const opts = { dust_floor: 37156, input_bytes: 37156, output_bytes: 41 };
  const input = (outpoint, value, confirmed = true) => ({ outpoint, value, spendable: true, confirmed });
  const coins = [input("a", 1000000000), input("b", 500037203), input("c", 500037203, false)];
  const exact = estimateInputs(opts, coins, 500000000, 1000);
  assert.equal(exact.inputs, 1);
  assert.equal(exact.change, false);
  assert.equal(exact.fee, 37203);
  const lower = estimateInputs(opts, coins, 499999500, 1000);
  assert.equal(lower.extra, 0);
  assert.equal(lower.fee, 37244);
  assert.equal(lower.changeValue, 499963256);
  const dust = estimateInputs(opts, coins, 499999500, 1000, new Set(["b"]));
  assert.equal(dust.extra, 500);
  assert.equal(dust.fee, 37703);
  const single = estimateInputs(opts, coins, 500000000, 1000, new Set(["a"]));
  assert.equal(single.changeValue, 499962756);
  assert.equal(single.fee, 37244);
  const split = estimateInputs(opts, coins, 500000000, 1000, null, 1000);
  assert.equal(split.fee, 78203);
  assert.equal(split.size, 78203);
  const both = estimateInputs(opts, coins, 1200000000, 1000);
  assert.equal(both.inputs, 2);
  assert.equal(both.changeValue + both.fee + both.amount, 1500037203);
  assert.equal(estimateInputs(opts, coins, 200000000, 1000, new Set(["bad"])).enough, false);
});

test("an empty queue has no invented countdown or guarantee", () => {
  const opts = { pool_state: "complete", pool: { count: 0 } };
  const result = waitWords(opts, { blocks: 1 }, String, String);
  assert.equal(result.head, "Next block possible");
  assert.match(result.text, /empty/);
  assert.doesNotMatch(result.text + result.pace, /goes first|confirms in|will confirm|60 s|1 min/i);
});

test("timing scales with recent measurements and block position only for reliable data", () => {
  const opts = { pool_state: "complete", pool: { count: 450 }, block_time_window: 120, block_secs: 52.6 };
  const words = (o, blocks, chain) => waitWords(o, { blocks, bytes_ahead: 5100000 }, String, String, chain);
  assert.match(words(opts, 1).pace, /53 s/);
  assert.match(words(opts, 2).pace, /105 s/);
  assert.match(words(opts, 2).text, /5100000/);
  assert.match(words(opts, 2).head, /2 blocks/);
  for (const pool_state of ["partial", "unreliable", "unavailable"]) {
    assert.equal(words({ ...opts, pool_state }, 1).pace, "");
  }
  assert.equal(words(opts, 1, { synced: false }).pace, "");
  assert.equal(words(opts, 1, { reachable: false }).pace, "");
  assert.equal(words(opts, null).pace, "");
  assert.doesNotMatch(words({ ...opts, block_time_window: 0 }, 1).pace, /53 s/);
});

test("fee share depends on the payment amount, with one fee per batch", () => {
  assert.equal(relativeFee(37244, 500000000), "0.00745%");
  assert.equal(relativeFee(37244, 1000000), "3.7244%");
  assert.equal(relativeFee(37244, 0), "");
  assert.equal(relativeFee(37244, 500000000000), "<0.00001%");
  const opts = { dust_floor: 37156, input_bytes: 37156, output_bytes: 41 };
  const split = estimateInputs(opts, [{ spendable: true, confirmed: true, value: 200000000 }], 100000000, 1000, null, 10);
  assert.equal(split.fee, 37613);
  assert.equal(split.recipients, 10);
});

test("0.0004 QBQ to one recipient, with a standard change output", () => {
  assert.equal(feeFor(37244, 1), 38);
  assert.equal(feeFor(37244, 10), 373);
  assert.equal(relativeFee(38, 40000), "0.095%");
  assert.equal(relativeFee(373, 40000), "0.9325%");
  assert.equal(relativeFee(37244, 40000), "93.11%");
  assert.equal(tierName({ rate: 1 }), "Economy");
  assert.equal(tierName({ rate: 10 }), "Standard");
  assert.equal(tierName({ rate: 1000, adaptive: true }), "Compatible");
});

test("an expired discount always needs a new user choice before charging more", () => {
  assert.deepEqual(retainRate([1, 10, 1000], 0), { rate: 1, confirm: false });
  assert.deepEqual(retainRate([10, 1000], 1), { rate: 10, confirm: true });
  assert.deepEqual(retainRate([1000], 10), { rate: 1000, confirm: true });
  assert.deepEqual(retainRate([1, 10, 1000], 10), { rate: 10, confirm: false });
  assert.deepEqual(retainRate([1000], 1001), { rate: 1000, confirm: false });
  assert.deepEqual(retainRate([], 1), { rate: 1, confirm: false });
});
