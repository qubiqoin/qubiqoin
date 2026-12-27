import test from "node:test";
import assert from "node:assert/strict";
import { bitcoinToUsd, percentOf, usdToBitcoin, bitcoinRate, shareOf, splitLots, availability } from "../shared/order-tools.js";

test("BTC per QBQ preserves eight places and marks repeating ratios", () => {
  assert.equal(bitcoinRate(36000,12000000000),"0.00000300");
  assert.equal(bitcoinRate(1,3),"≈0.333333333333");
  assert.equal(bitcoinRate(2000,2100000000000000),"≈0.000000000001");
  assert.equal(bitcoinRate(1,0),"—");
});
test("budget shortcuts never round up", () => {
  assert.equal(shareOf(11,30),3);
  assert.equal(shareOf(11,50),5);
  assert.equal(shareOf(2100000000000000,100),2100000000000000);
  for(const n of [null,0,-4,2.3,Number.MAX_SAFE_INTEGER])assert.equal(shareOf(n,30),null);
});
test("a split preserves both exact totals or refuses undersized lots", () => {
  for (const count of [1,2,3,4]) {
    const lots=splitLots(12590000001,40003,count);
    assert.equal(lots.length,count);
    assert.equal(lots.reduce((t,l)=>t+l.qbq_qubits,0),12590000001);
    assert.equal(lots.reduce((t,l)=>t+l.btc_sats,0),40003);
  }
  for(const args of [[399999,8000,4],[400000,7999,4],[500000,10000,5],[500000,10000,0]])assert.equal(splitLots(...args),null);
});
test("availability requires a recent feed and a bounded live signal", () => {
  const t=1800000000, row={state:"open",expires:t+600,maker_online_until:t+60};
  assert.equal(availability(row,t,t),"Online");
  assert.equal(availability(row,t,t+60),"Offline");
  assert.equal(availability(row,t,t+90),"Unknown");
  for(const n of [undefined,null,t+91,"bad"])assert.equal(availability({...row,maker_online_until:n},t,t),"Unknown");
});

test("USD conversion uses whole BTC base units and never exceeds the cap", () => {
  assert.equal(usdToBitcoin("49.47",4947000), 100000);
  assert.equal(bitcoinToUsd(100000,4947000), "49.47");
  assert.equal(bitcoinToUsd(1,50000000), "0.01");
  assert.equal(usdToBitcoin("12.5",10000000),12500);
  for (const cents of [null, 0, -1, 123.4, 1e11]) {
    assert.equal(usdToBitcoin("1.99",cents), null);
    assert.equal(bitcoinToUsd(1234,cents),"");
  }
  for(const input of ["1.999","0","0.00", "1e2", "$2", "-3", ".50", null, "99999999999999999999999999"]) {
    assert.equal(usdToBitcoin(input,4947000),null);
  }
  for(let cents=103; cents<30000; cents+=109) {
    const n=usdToBitcoin("22.33",cents);
    assert(n*cents<=2233e8 && (n+1)*cents>2233e8);
  }
});
test("slider uses integer percentages and never overspends", () => {
  for(const n of [0,-1,23.5,101,Infinity,"100"]) assert.equal(percentOf(10000,n),null);
  for(const n of [1,77,124037,2099999999999999]) {
    for(let i=1;i<=100;i++)assert.equal(percentOf(n,i),Number(BigInt(i)*BigInt(n)/100n)||null);
  }
});
