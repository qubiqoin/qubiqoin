import test from "node:test";
import assert from "node:assert/strict";
import { readLockedBook } from "../shared/locked-book.js";
import { activeWallets } from "../shared/active-wallets.js";

const now = 1_800_000_000;
const hash = n => n.toString(16).padStart(64,"0");
function quote(n, key, amount, side = "buy") {
  const bid = side === "buy";
  return {
    id:hash(n), txid:hash(n+1024), side, vout:0, owner:(bid ? "02" : "") + hash(key),
    btc_sats:bid ? amount : 2000, qbq_qubits:bid ? 100000 : amount,
    confirmations:6, checked_at:now, created:now-300, expires:now+300,
    unlock:now + 50*86400
  };
}
function read(quotes, changes={}) {
  return readLockedBook({ version:2, network:"mainnet", pair:"QBQ/BTC", mode:"locked_quotes",
    settlement:false, time:now, qbq_ready:true, btc_ready:true, quotes, ...changes }, now);
}

test("rank only the locked side of each quote and group by full public key", () => {
  const rows = [quote(1,1,2200), quote(2,1,2500), quote(3,2,4500), quote(4,1,440000,"sell")];
  const {buyers, sellers} = activeWallets(read(rows), now);
  assert.equal(buyers.total,9200n);
  assert.equal(buyers.keys,2);
  assert.deepEqual(buyers.leaders.map(r=>[r.rank,r.amount,r.count]), [[1,4700n,2],[2,4500n,1]]);
  assert.equal(sellers.total,440000n);
  assert.equal(sellers.keys,1);
  assert.equal(sellers.leaders.length,1);
  assert.ok(buyers.leaders.every(r=>r.label.length<20 && !("key" in r)));
  assert.deepEqual(activeWallets(read([rows[0], quote(5,0x1000001,2600)]), now).buyers.keys,2);
});

test("limit the display, keep all totals exact, and give equal amounts the same rank", () => {
  const amounts = [2000, 4000, 4000, 3200, 2800, 2400];
  const rows = amounts.map((x,i)=>quote(i+1,i+1,x));
  const {buyers} = activeWallets(read(rows),now);
  assert.equal(buyers.keys,6);
  assert.equal(buyers.total,18400n);
  assert.deepEqual(buyers.leaders.map(r=>r.rank),[1,1,3,4,5]);
  assert.deepEqual(activeWallets(read(rows.reverse()),now).buyers,buyers);
  const large = Array.from({length:5},(_,i)=>quote(i+1,1,2_099_999_999_999_999));
  assert.equal(activeWallets(read(large),now).buyers.leaders[0].amount,10_499_999_999_999_995n);
});

test("stale, expired, duplicate, offline and archived entries cannot remain ranked", () => {
  const q = quote(1,1,3000);
  for (const book of [null,read([q,q]), read([q],{mode:"cancel_only"}),
    read([q],{settlement:true}),read([],{btc_ready:false}),read([],{qbq_ready:false})]) {
    assert.equal(activeWallets(book,now),null);
  }
  assert.equal(activeWallets(read([q]),now+31),null);
  assert.equal(activeWallets(read([{...q,created:now-599,expires:now+1}]),now+1),null);
  assert.equal(activeWallets(read([q]),now-16),null);
  assert.equal(activeWallets(read([]),now).buyers.keys,0);
});
