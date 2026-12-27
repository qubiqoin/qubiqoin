import test from "node:test";
import assert from "node:assert/strict";
import { action, allowed, fresh, lookupId, marketSnapshot, mine, now, sameRow } from "../../../integrations/chrome/market.mjs";

const time=now(), owner="b".repeat(64), partner="c".repeat(64);
const row={id:"a".repeat(64),maker:owner,taker:null,state:"open",side:"sell",
  created:time-10,expires:time+3600,updated:time,qbq_qubits:150000,btc_sats:3000,maker_online_until:null};
const closed={...row,id:"d".repeat(64),state:"cancelled"};
const snapshot={version:1,network:"mainnet",pair:"QBQ/BTC",mode:"cancel_only",settlement:false,
  time,price:null,orders:[],trades:[],requests:[],history:[],legacy_requests:[row],activity:[closed]};

test("Archive records never enter the executable book",()=>{
  const result=marketSnapshot(snapshot);
  assert.equal(result.all.size,2);
  assert.equal(result.requests.length,0);
  assert.ok(fresh(result,time));
  assert.ok(!fresh(result,time+91));
  assert.ok(sameRow(result.all.get(row.id),row));
  assert.equal(lookupId("https://qubiqoin.com/exchange/#"+row.id),row.id);
  for(const patch of [{mode:"live"},{orders:[row]},{requests:[row]},{trades:[row]},{price:0},
    {history:[row]},{activity:[row]}, {settlement:true},{legacy_requests:[closed]},
    {legacy_requests:[{...row,maker_online_until:time+90}]},{legacy_requests:[row,row]}])
    assert.throws(()=>marketSnapshot({...snapshot,...patch}));
});

test("Only a participant can cancel before expiry. No new match, publication or presence",()=>{
  assert.ok(mine(row,owner));
  assert.equal(action("cancel",row).id,row.id);
  const matched={...row,state:"matched",taker:partner};
  assert.ok(!allowed("cancel",row,partner));
  assert.ok(allowed("cancel",matched,partner));
  assert.ok(allowed("cancel",matched,owner));
  assert.ok(!allowed("cancel",matched,owner,row.expires));
  assert.ok(!allowed("cancel",closed,owner));
  for(const kind of ["publish","match","presence"]){
    assert.ok(!allowed(kind,row,owner));
    assert.throws(()=>action(kind,row));
  }
});
