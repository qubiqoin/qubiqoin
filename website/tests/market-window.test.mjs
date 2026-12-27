import test from "node:test";
import assert from "node:assert/strict";
import { readArchive } from "../shared/market-window.js";

const now = 1_800_000_000;
const id = n => n.toString(16).padStart(64, "0");
const open = {
  id:id(1), maker:"a".repeat(64), taker:null, maker_online_until:null,
  state:"open", side:"sell", btc_sats:2000, qbq_qubits:100000,
  created:now-1200, updated:now-1199, expires:now+600
};
const matched = {...open, id:id(2), state:"matched", taker:"b".repeat(64), updated:now-900};
const cancelled = {...matched, id:id(3), state:"cancelled", updated:now-30};
const expired = {...open, id:id(4), state:"expired", updated:now-30, expires:now-30};
const data = {
  version:1, network:"mainnet", pair:"QBQ/BTC", time:now, mode:"cancel_only",
  settlement:false, price:null, orders:[], trades:[], requests:[], history:[],
  legacy_requests:[open,matched], activity:[expired,cancelled]
};
const parse = change => readArchive({...data,...change},now);

test("the archive sorts each ID once by update time, breaking ties by ID", () => {
  const rows = [cancelled,expired,matched,open];
  assert.deepEqual(parse({}), rows);
  assert.deepEqual(parse({fx:{cents:5000000}, btc_usd_days:[{cents:5000000}]}),rows);
  assert.deepEqual(data.activity, [expired,cancelled]);
  assert.deepEqual(parse({legacy_requests:[],activity:[]}), []);
});

test("obsolete, partial and trading feeds fail closed, including otherwise valid terms", () => {
  for (const value of [undefined,null,{},[],false]) assert.equal(readArchive(value,now),null);
  for (const field of Object.keys(data)) {
    const copy = {...data};
    delete copy[field];
    assert.equal(readArchive(copy,now),null,field);
  }
  for (const change of [
    {version:2}, {network:"devnet"}, {pair:"BTC/QBQ"}, {mode:"open"},
    {settlement:true}, {price:0}, {price:{satsPerQbq:2,confidence:99}},
    {legacy_requests:null}, {activity:{}}, {requests:[open],activity:[open]},
    {orders:[open]}, {trades:[matched]}, {history:[{day:now,ask:open}]}
  ]) assert.equal(parse(change),null,JSON.stringify(change));
});

test("archive time, expiry and retention have strict boundaries", () => {
  assert.ok(parse({time:now+15}));
  for (const time of [now+16,now-90,now+0.5,String(now)]) assert.equal(parse({time}),null);
  assert.ok(parse({time:now-89,activity:[]}));
  assert.equal(parse({legacy_requests:[{...open,expires:now}]}),null);
  assert.ok(parse({activity:[{...expired,expires:now,updated:now}]}));
  const end = seconds => ({...expired, created:now-seconds-600, updated:now-seconds, expires:now-seconds});
  assert.ok(parse({activity:[end(86399)]}));
  assert.equal(parse({activity:[end(86400)]}),null);
  assert.equal(parse({activity:[end(86401)]}),null);
});

test("a repeated ID, a misplaced state or a live maker invalidates the entire archive", () => {
  for (const change of [
    {legacy_requests:[open,open]}, {activity:[expired,expired]},
    {activity:[{...cancelled,id:open.id}]}, {legacy_requests:[cancelled]}, {legacy_requests:[expired]},
    {activity:[{...open,id:id(5)}]}, {activity:[{...matched,id:id(5)}]},
    {activity:[{...expired,expires:now+1}]}, {activity:[{...cancelled,maker_online_until:now-1}]}
  ]) assert.equal(parse(change),null);
  for (const change of [
    {taker:matched.taker}, {state:"matched"}, {state:"matched",taker:open.maker}, {state:"settled"},
    {maker_online_until:now+90}, {maker_online_until:undefined}, {side:"swap"},
    {id:"A".repeat(64)}, {maker:"short"}, {taker:"unknown"}, {updated:now+1},
    {expires:open.created+599}, {expires:open.created+30*86400+1}, {updated:open.created-91},
    {btc_sats:1999}, {btc_sats:2000.1}, {qbq_qubits:99999}, {qbq_qubits:2_100_000_000_000_001}
  ]) assert.equal(parse({legacy_requests:[{...open,...change}]}),null,JSON.stringify(change));
  assert.equal(parse({activity:[null]}),null);
});

test("the combined record limit applies to the legacy and closed lists together", () => {
  const legacy_requests = Array.from({length:1022},(_,i)=>({...open,id:id(i+10)}));
  assert.equal(parse({legacy_requests}).length,1024);
  assert.equal(parse({legacy_requests:[...legacy_requests,open]}),null);
});
