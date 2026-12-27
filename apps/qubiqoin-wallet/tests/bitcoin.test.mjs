import test from "node:test";
import assert from "node:assert/strict";
import { checkedBalance, depositUri, refreshDelay, requestFigures } from "../ui/bitcoin.mjs";

// The native wallet verifies checksums and owns address derivation.
// Here the boundary is the account, network and response shape.
const address = "bc1q" + "p".repeat(38);
const result = { network:"bitcoin", address, sats:125, pending:250 };
const local = { network:"regtest", address:"bcrt1q" + "p".repeat(38) };

test("the QR payload contains only the current Bitcoin destination", () => {
  assert.equal(depositUri(result,"bitcoin"), "bitcoin:" + address);
  assert.equal(depositUri(local,"regtest"), "bitcoin:" + local.address);
  assert.throws(() => depositUri(result,"regtest"));
  assert.throws(() => depositUri(local,"bitcoin"));
  assert.throws(() => depositUri(result,"bitcoin","bc1q" + "m".repeat(38)));
  for (const bad of ["", local.address, address + "?amount=10", address + " ", address.slice(0,-2)])
    assert.throws(() => depositUri({ ...result, address:bad }, "bitcoin"));
});

test("an incomplete or misdirected balance cannot be mistaken for zero", () => {
  assert.deepEqual(checkedBalance(result,"bitcoin",false,address), { sats:125,pending:250 });
  assert.deepEqual(checkedBalance({network:"regtest",sats:0,pending:1},"regtest",true), { sats:0,pending:1 });
  assert.throws(() => checkedBalance(result,"regtest",true));
  assert.throws(() => checkedBalance(result,"bitcoin",false,local.address));
  for (const pending of [undefined, null, -1, 0.01, "0", Number.MAX_SAFE_INTEGER, 2100000000000000])
    assert.throws(() => checkedBalance({ ...result, pending },"bitcoin",false,address));
});

test("visible live checks back off on failures and cap retries at five minutes", () => {
  assert.deepEqual([0,1,2,3,4,5,6].map(n=>refreshDelay(false,n)), [15000,30000,60000,120000,240000,300000,300000]);
  assert.deepEqual([0,1,2,3,4,5,6].map(n=>refreshDelay(true,n)), [10000,20000,40000,80000,160000,300000,300000]);
});

test("BTC request amounts and available capacity never replace the confirmed wallet balance", () => {
  const quote = {version:1,pair:"BTC/USD",cents:4987000,at:Math.floor(Date.now()/1000),sources:["kraken","gemini"]};
  const order = {side:"buy",used:80000n,spendable:100000,left:20000};
  assert.deepEqual(requestFigures(order,100000,"BTC",quote),{
    requested:"0.00080000 BTC",available:"0.00020000 BTC",value:"≈ $9.97",short:false
  });
  assert.equal(requestFigures(order,null,"BTC",quote).available,"—");
  assert.equal(requestFigures(order,200000,"BTC",quote).value,"");
  assert.equal(requestFigures({...order,left:100000},100000,"BTC").available,"—");
  assert.equal(requestFigures(order,100000,"BTC",{...quote,at:1}).value,"");
  assert.equal(requestFigures({...order,used:0n},100000,"BTC"),null);
  assert.equal(requestFigures(order,100000,"QBQ"),null);
  assert.equal(requestFigures(null,100000,"BTC"),null);
});

test("QBQ request totals retain exact base units even when overcommitted", () => {
  const sale = {side:"sell",used:600000001n,spendable:10000000000,left:9399999999};
  assert.deepEqual(requestFigures(sale,10000000000,"QBQ"),{
    requested:"6.00000001 QBQ",available:"93.99999999 QBQ",value:"",short:false
  });
  assert.deepEqual(requestFigures({...sale,used:9007199254740993n,left:0},10000000000,"QBQ"),{
    requested:"90071992.54740993 QBQ",available:"0.00000000 QBQ",value:"",short:true
  });
});
