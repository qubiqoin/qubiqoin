import test from "node:test";
import assert from "node:assert/strict";
import { fillCandles, requestDepth } from "../shared/exchange-chart.js";

const row = (side, price, quantity, at) => ({
  side, amount: BigInt(quantity) * 100000000n, sats: BigInt(price) * BigInt(quantity), at
});

test("depth groups identical rational levels and accumulates from the best offer on each side", () => {
  const rows = [row("buy", 102, 7), row("sell", 110, 9), row("buy", 104, 5),
    row("sell", 108, 6), row("sell", 110, 3), row("buy", 102, 2)];
  assert.deepEqual(requestDepth(rows, "buy"), [
    {side:"buy",rate:104,quantity:5}, {side:"buy",rate:102,quantity:14}
  ]);
  assert.deepEqual(requestDepth(rows, "sell"), [
    {side:"sell",rate:108,quantity:6}, {side:"sell",rate:110,quantity:18}
  ]);
  assert.deepEqual(requestDepth([], "buy"), []);
  assert.equal(rows[0].sats, 714n);
});

test("candles use UTC boundaries, sort fills, sum qubits and keep missing intervals empty", () => {
  const trades = [[901,21], [900,20], [965,17], [902,25], [2700,27], [2741,50], [899,41]]
    .map(([at,rate]) => row(null,rate,3,at));
  assert.deepEqual(fillCandles(trades, 900, 2740, 3), [
    {at:900,open:20,high:25,low:17,close:17,volume:1200000000n},
    {at:2700,open:27,high:27,low:27,close:27,volume:300000000n}
  ]);
  assert.deepEqual(fillCandles([], 3600, 2740), []);
  assert.equal(trades[0].at,901);
});
