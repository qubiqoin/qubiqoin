import test from "node:test";
import assert from "node:assert/strict";
import { action, allowed, decimal, fresh, link, lookupId, marketSnapshot, mine, now, parseUnits, sameRow } from "./market.mjs";

const at = now(), maker = "a".repeat(64), taker = "b".repeat(64);
const open = { id:"1".repeat(64), maker, side:"sell", qbq_qubits:100_000_000, btc_sats:2000, state:"open",
  created:at - 600, updated:at - 600, expires:at + 86400, maker_online_until:null, taker:null };
const matched = {...open, id:"2".repeat(64), taker, state:"matched", updated:at-300};
const closed = {...matched, id:"3".repeat(64), state:"cancelled", updated:at};
const expired = {...open, id:"4".repeat(64), state:"expired", expires:at, updated:at};
const feed = { version:1, network:"mainnet", pair:"QBQ/BTC", time:at, mode:"cancel_only", price:null,
  settlement:false, orders:[], requests:[], activity:[closed,expired], history:[], trades:[], legacy_requests:[open,matched] };

test("legacy records are accessible by ID and never enter a request book", () => {
  const value = marketSnapshot(feed);
  assert.deepEqual([...value.all.values()],[open,matched,closed,expired]);
  assert.equal(value.requests.length,0);
  assert.equal(value.orders.length + value.trades.length + value.history.length,0);
  assert.equal(value.price,null);
  assert.equal(fresh(value,at+90),true);
  assert.equal(fresh(value,at+91),false);
  assert.equal(fresh(value,at-91),false);
  assert.equal(marketSnapshot({...feed,activity:[],legacy_requests:[]}).all.size,0);
});

test("the archive rejects trading, presence, prices and earlier modes", () => {
  for (const wrong of [
    {version:2}, {network:"devnet"}, {pair:"BTC/QBQ"}, {mode:undefined}, {mode:"live"},
    {settlement:true}, {settlement:0}, {settlement:undefined},
    {price:{satsPerQbq:1250,confidence:85}}, {price:0}, {price:undefined},
    {orders:[open]}, {orders:null}, {orders:undefined}, {trades:[matched]}, {trades:{}}, {trades:undefined},
    {requests:[open]}, {requests:null}, {history:[expired]}, {history:undefined},
    {legacy_requests:[{...open,maker_online_until:at+30}]}, {legacy_requests:[{...open,maker_online_until:undefined}]},
    {activity:[{...closed,maker_online_until:at-10}]}
  ]) assert.throws(() => marketSnapshot({...feed,...wrong}),/Invalid cancellation archive/);
});

test("active and closed records must be valid, distinct and correctly classified", () => {
  for (const wrong of [
    {legacy_requests:undefined},{activity:undefined},{activity:[null]}, {legacy_requests:[open,open]},
    {activity:[closed,closed]}, {activity:[open]}, {legacy_requests:[closed]}, {legacy_requests:[expired]},
    {activity:[{...closed,id:matched.id}]}, {activity:[{...expired,expires:at+1}]},
    {legacy_requests:[{...open,expires:at}]}, {legacy_requests:[{...matched,taker:null}]},
    {legacy_requests:[{...matched,taker:maker}]}, {legacy_requests:[{...open,taker}]},
    {legacy_requests:[{...open,created:at+91}]}, {legacy_requests:[{...open,updated:at+1}]},
    {legacy_requests:[{...open,maker:"invalid"}]}, {legacy_requests:[{...open,btc_sats:20.1}]},
    {legacy_requests:[{...open,expires:open.created+30*86400+1}]},
  ]) assert.throws(() => marketSnapshot({...feed,...wrong}),/Invalid cancellation archive/);
});

test("only a participant can cancel a still-active record", () => {
  assert.ok(mine(matched,taker));
  assert.ok(allowed("cancel",matched,taker,at));
  assert.ok(allowed("cancel",open,maker,at));
  assert.ok(!allowed("cancel",open,taker,at));
  assert.ok(!allowed("cancel",matched,"c".repeat(64),at));
  assert.ok(!allowed("cancel",open,maker,open.expires));
  assert.ok(!allowed("cancel",closed,maker,at));
  assert.ok(!allowed("cancel",expired,maker,at));
  assert.ok(!allowed("cancel",{...open,maker_online_until:at+1},maker,at));
  assert.ok(!sameRow(open,{...open,side:"buy"}));
  assert.ok(!sameRow(open,{...open,btc_sats:4000}));
});

test("the only constructed action is a cancellation with the original fixed terms", () => {
  for (const kind of ["publish","match","presence","settle",""]) {
    assert.equal(allowed(kind,open,maker,at),false);
    assert.equal(allowed(kind,open,taker,at),false);
    assert.throws(() => action(kind,open));
  }
  for (const row of [closed,expired]) assert.throws(() => action("cancel",row));
  const msg = action("cancel",matched);
  assert.equal(msg.kind,"cancel");
  for (const key of ["side","id","qbq_qubits","btc_sats","expires"]) assert.equal(msg[key],matched[key]);
  assert.match(msg.nonce,/^[a-f0-9]{32}$/);
});

test("exact integer amounts and canonical links to archived requests", () => {
  assert.equal(parseUnits("0.001",100000),100000);
  assert.equal(decimal(2000),"0.00002000");
  assert.equal(decimal(parseUnits("20999999.99999999",2000)),"20999999.99999999");
  for (const input of ["0.00001999","0.123456789","-1","+3","2E4",".2","21000000.00000001"])
    assert.equal(parseUnits(input,2000),null);
  assert.equal(lookupId(link(open.id)),open.id);
  assert.equal(lookupId("https://qubiqoin.com/echange/#"+open.id),open.id);
  assert.equal(lookupId(link(open.id).replace(".com",".com.invalid")),null);
  assert.equal(lookupId(open.id+"0"),null);
});
