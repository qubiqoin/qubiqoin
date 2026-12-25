import test from "node:test";
import assert from "node:assert/strict";
import { readFx, dollarEstimate, unsignedDraft, requestedTotal, usdSats, usdMax } from "../shared/market-quote.js";

const now = 1_810_000_000;
const quote = { version:1, pair:"BTC/USD", at:now-1, cents:8500000, sources:["bitstamp","kraken"] };

test("display-only quotes need two names and expire on the original timestamp", () => {
  assert.equal(readFx(quote, now), quote);
  assert.equal(readFx(quote, quote.at+119), quote);
  assert.equal(readFx(quote, quote.at+120), null);
  assert.equal(readFx(null, now), null);
  for (const field of [{at:now+1},{pair:"QBQ/BTC"},{version:2},{sources:["kraken"]},
      {sources:["gemini","gemini"]},{sources:["other","gemini"]},{cents:0},{cents:0.5}]) {
    assert.equal(readFx({...quote,...field}, now), null);
  }
});

test("each dollar total and unit price rounds once without a binary floating point", () => {
  assert.equal(dollarEstimate(quote, 100000000n), "$85,000.00");
  assert.equal(dollarEstimate(quote, 10755n), "$9.14");
  assert.equal(dollarEstimate(quote, 10755n, 45_00000000n), "$0.20315");
  assert.equal(dollarEstimate(quote, 1n), "<$0.01");
  assert.equal(dollarEstimate(null, 10755n), "—");
});

test("clipboard drafts contain only visible validated terms", () => {
  assert.equal(unsignedDraft("buy","0045.000","0.00010755","24").text, "QBQ/BTC buy 45 QBQ for 0.00010755 BTC 24h");
  assert.equal(unsignedDraft("sell",".001","0.00002","6").text, "QBQ/BTC sell 0.001 QBQ for 0.00002 BTC 6h");
  for (const invalid of ["0.00099999","1e9","12 QBQ","21000001","-4","1.234567890","1,000"]) {
    assert.equal(unsignedDraft("buy",invalid,"0.2","24"), null);
  }
  assert.equal(unsignedDraft("buy","1","0.00001999","24"), null);
  assert.equal(unsignedDraft("sell","1","0.1","0"), null);
  assert.equal(unsignedDraft("buy BTC","1","0.1","6"), null);
});

test("buyer rounds down, seller rounds up and USD budgets never round up", () => {
  const ask = {side:"sell", amount:300000000n, sats:5000n};
  assert.equal(requestedTotal("buy",200000000n,ask),3333n);
  assert.equal(requestedTotal("sell",200000000n,{...ask,side:"buy"}),3334n);
  assert.equal(requestedTotal("sell",200000000n,ask),null);
  assert.equal(usdSats("9.14174999",quote),10754n);
  assert.equal(usdSats("9.14175",quote),10755n);
  assert.equal(usdSats(usdMax(100019n,quote),quote),100019n);
  assert.equal(usdSats("0.00000001",quote),null);
  assert.equal(usdMax(2100000000000000n,quote),"");
});

test("new day presets round-trip as hours and the legacy clipboard format still parses", () => {
  for (const hours of ["1","6","12","24","72","168","336","720"]) {
    assert.equal(unsignedDraft("buy","25","0.00015",hours).text, "QBQ/BTC buy 25 QBQ for 0.00015 BTC "+hours+"h");
  }
  for (const invalid of ["0","30","720.0","12d","0720","721","744","1e3",720]) {
    assert.equal(unsignedDraft("buy","25","0.00015",invalid), null);
  }
});
