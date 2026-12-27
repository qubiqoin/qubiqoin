import test from "node:test";
import assert from "node:assert/strict";
import { bitcoinPerQBQ, readMarketWindow, chartWindow } from "../shared/market-window.js";

const DAY = 86400, today = DAY * 21000, now = today + 3600;
const ask = { btc_sats: 36000, qbq_qubits: 120_00000000 };
const bid = { ...ask, btc_sats: 24000 };
const request = { ...ask, state:"open", side:"sell", taker:null, created:now-500, expires:now+60 };
const fx = { version:1, pair:"BTC/USD", at:now-1, cents:5000000, sources:["kraken","gemini"] };
const sample = { day:today-DAY, at:today-300, fx_cents:6000000, fx_at:today-419, ask, bid };
const data = {
  time:now, version:1, network:"mainnet", pair:"QBQ/BTC", settlement:false, fx,
  requests:[request, {...request,...bid,side:"buy"}], history:[sample],
  btc_usd_days:[{day:today-DAY, cents:5500000}]
};

test("QBQ unit prices show eight BTC decimals, with sub-unit and rounding cases", () => {
  assert.equal(bitcoinPerQBQ(ask), "0.00000300 BTC");
  assert.equal(bitcoinPerQBQ({...ask, btc_sats:36060}), "0.00000301 BTC");
  assert.equal(bitcoinPerQBQ({...ask, qbq_qubits:21000000_00000000}), "<0.00000001 BTC");
  assert.equal(bitcoinPerQBQ({...ask, btc_sats:0}), "—");
});

test("the QBQ chart uses each day’s observed conversion and ignores Bitcoin closes", () => {
  const model = readMarketWindow(data, now);
  for (const period of [7,30]) {
    const {rows,unit} = chartWindow(model,period);
    assert.equal(unit, "USD");
    assert.equal(rows.length, period);
    assert.equal(rows.at(-3).ask, null);
    assert.equal(rows.at(-2).askLabel, "$0.18");
    assert.equal(rows.at(-1).askLabel, "$0.15");
    assert.equal(rows.at(-1).bidLabel, "$0.10");
    assert.ok(rows.every(row => !("btc" in row)));
    assert.deepEqual(rows, chartWindow(readMarketWindow({...data, btc_usd_days:[]},now),period).rows);
  }
});

test("a thin or empty QBQ market never falls back to the Bitcoin chart", () => {
  for (const requests of [[], [request]]) {
    const model=readMarketWindow({...data, history:[], requests},now);
    const {rows}=chartWindow(model,30);
    assert.equal(rows.filter(row=>row.ask!==null).length,requests.length);
    assert.ok(rows.every(row=>row.bid===null && !("btc" in row)));
    assert.equal(rows.at(-1).askLabel,requests.length ? "$0.15" : undefined);
  }
});

test("an expired, absent or future quote changes the entire selected window to BTC", () => {
  for(const invalid of [{fx_at:sample.at-120}, {fx_at:null}, {fx_at:sample.at+1}, {fx_cents:0}]) {
    const model = readMarketWindow({...data,history:[{...sample,...invalid}]}, now);
    const {unit,rows} = chartWindow(model,7);
    assert.equal(unit, "BTC");
    assert.equal(rows.at(-1).askLabel, "0.00000300 BTC");
    assert.equal(rows.at(-2).bidLabel, "0.00000200 BTC");
  }
  const model = readMarketWindow({...data,fx:{...fx,at:now-120}},now);
  assert.equal(model.fx, null);
  assert.equal(chartWindow(model,30).unit, "BTC");
  assert.equal(chartWindow(model,30).rows.at(-1).askLabel, "0.00000300 BTC");
  const old = { ...sample, day:today-10*DAY, at:today-10*DAY+10, fx_at:null };
  const mixed = readMarketWindow({...data,history:[old,sample]},now);
  assert.equal(chartWindow(mixed,7).unit,"USD");
  assert.equal(chartWindow(mixed,30).unit,"BTC");
});

test("only active public requests compete for best ask and bid, stale feeds disappear", () => {
  const requests=[...data.requests, {...request,btc_sats:30000}, {...request,side:"buy",btc_sats:29000},
    {...request,btc_sats:2000,taker:"taken"}, {...request,btc_sats:2000,expires:now},
    {...request,side:"buy",btc_sats:60000,state:"closed"}];
  const model=readMarketWindow({...data,requests},now);
  assert.equal(model.ask.btc_sats,30000);
  assert.equal(model.bid.btc_sats,29000);
  assert.equal(readMarketWindow(data,now+60).ask,null);
  assert.equal(readMarketWindow(data,now+91),null);
  assert.equal(readMarketWindow({...data,network:"testnet"},now),null);
});
