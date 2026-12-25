import test from "node:test";
import assert from "node:assert/strict";
import { fillCandles, requestDepth, requestHistory, requestBalance } from "../shared/exchange-chart.js";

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

const DAY=86400, today=21000*DAY, asOf=today+1000;
const sample=(offset,ask=210,bid=200)=>({
  day:today-offset*DAY,at:asOf-offset*DAY,fx_at:asOf-offset*DAY-10,fx_cents:8500000,
  bid:bid ? {qbq_qubits:10000000000,btc_sats:bid*100} : null,
  ask:ask ? {qbq_qubits:10000000000,btc_sats:ask*100} : null
});

test("daily history honors UTC bounds, missing days, missing sides and original quote age", () => {
  const rows=[sample(29), sample(7), sample(6,null), sample(0,220,null)];
  assert.equal(requestHistory(rows,asOf,30).length,4);
  const week=requestHistory(rows,asOf,7);
  assert.equal(week.length,2);
  assert.equal(week[0].ask,null);
  assert.equal(week[0].bid,200);
  assert.equal(week[1].bid,null);
  assert.equal(week[1].ask,220);
  rows.at(-1).fx_at=asOf-120;
  const usd=requestHistory(rows,asOf,7,true);
  assert.ok(Math.abs(usd[0].bid-0.17) < Number.EPSILON);
  assert.equal(usd[1].ask,null);
  assert.equal(requestHistory(rows,asOf,7)[1].ask,220);
});

test("reject inconsistent history independently of the order book", () => {
  const valid=sample(0);
  for(const rows of [null,[null],[sample(30)],[sample(0),sample(2)],[valid,valid],
      [{...valid,day:today+1}],[{...valid,at:asOf+1}],[{...valid,ask:{qbq_qubits:0,btc_sats:2000}}],
      [{...valid,at:today-1}],Array(31).fill(valid)]) {
    assert.deepEqual(requestHistory(rows,asOf,30),[]);
  }
  assert.equal(requestBalance([]),null);
  assert.equal(requestBalance([row("sell",10,2),row("buy",12,1)]),333);
  assert.equal(requestBalance([row("buy",10,20000000)]),1000);
});
