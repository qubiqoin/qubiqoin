import test from "node:test";
import assert from "node:assert/strict";
import { checkedBalance, depositUri, refreshDelay } from "../ui/bitcoin.mjs";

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
