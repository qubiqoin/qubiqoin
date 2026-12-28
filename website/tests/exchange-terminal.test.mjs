import test from "node:test";
import assert from "node:assert/strict";
import { quoteStats } from "../shared/exchange-terminal.js";

const quote = (side, qbq_qubits, btc_sats, id = "a") =>
  ({ side, qbq_qubits, btc_sats, id, created: 1700000000 });

test("Best prices sort by the full ratio and total only the locked side", () => {
  const rows = [quote("buy", 400000000, 18000),quote("sell", 100000000, 8000),
    quote("buy", 200000000, 10000),quote("sell", 500000000, 31250)];
  const s = quoteStats(rows);
  assert.equal(s.ask, rows[3]);
  assert.equal(s.bid, rows[2]);
  assert.equal(s.spread, "20.00%");
  assert.equal(s.offered, 600000000n);
  assert.equal(s.requested, 28000n);
});

test("Empty and one-sided books do not produce a synthetic spread", () => {
  assert.equal(quoteStats([]).spread, "—");
  assert.equal(quoteStats([quote("buy", 100000000, 3000)]).spread, "—");
  const crossed = [quote("buy", 100000000, 4001),quote("sell", 100000000, 4000)];
  assert.equal(quoteStats(crossed).spread, "Crossed");
  assert.equal(quoteStats([...crossed,quote("sell", 100000000, 5000)]).ask, crossed[1]);
});

test("Tiny price differences and large aggregate amounts retain integer precision", () => {
  const q = 2000000000000000;
  const lower = quote("sell", q, q-1);
  const higher = quote("sell", q+1, q);
  assert.equal(quoteStats([higher,lower]).ask, lower);
  assert.equal(quoteStats(Array(10).fill(higher)).offered, 20000000000000010n);
});
