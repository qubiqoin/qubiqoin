import test from "node:test";
import assert from "node:assert/strict";
import { estimateInputs, feeFor, MAX_RECIPIENTS, parseSplitList, splitAmounts, waitWords } from "../ui/spend.js";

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

test("an empty mempool gives an estimate without guaranteeing first place or finality", () => {
  const opts = { pool: { count: 0 }, block_secs: 60 };
  const result = waitWords(opts, { blocks: 1 }, String, String);
  assert.match(result.head, /Estimate/);
  assert.doesNotMatch(result.text, /goes first|confirms in|will confirm/i);
});
