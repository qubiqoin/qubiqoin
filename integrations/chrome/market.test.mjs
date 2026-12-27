import test from "node:test";
import assert from "node:assert/strict";
import { action, allowed, book, decimal, fresh, link, lookupId, marketSnapshot, mine, now, parseUnits, REQUEST_HOURS, requestLifetime, suggest } from "./market.mjs";

const at = now(), maker = "a".repeat(64), taker = "b".repeat(64);
const row = { id:"1".repeat(64), maker, side:"sell", qbq_qubits:100_000_000, btc_sats:2000, state:"open",
  created:at, updated:at, expires:at + 86400, taker:null };
const feed = { version:1, network:"mainnet", pair:"QBQ/BTC", time:at, price:null, settlement:false,
  orders:[], requests:[row], activity:[row], trades:[] };

test("public requests never become orders, trades or a price", () => {
  const value = marketSnapshot(feed);
  assert.equal(value.all.size, 1);
  assert.equal(value.price, null);
  assert.equal(value.orders.length + value.trades.length, 0);
  assert.equal(fresh(value, at + 90), true);
  assert.equal(fresh(value, at + 91), false);
  assert.equal(fresh(value, at - 91), false);
  for (const wrong of [{version:2}, {network:"devnet"}, {pair:"BTC/QBQ"}, {settlement:true},
      {price:{satsPerQbq:3,confidence:101}}, {orders:[{...row, btc_sats:20.1}]},
      {activity:[{...row, side:"buy"}]}, {requests:[row,row]}, {requests:[{...row,maker:"<img>"}]}]) {
    assert.throws(() => marketSnapshot({...feed, ...wrong}));
  }
});

test("Mainnet v1 rejects settlement claims even when the amounts and price look valid", () => {
  const fx = {version:1, pair:"BTC/USD", at, cents:5000000, sources:["kraken","gemini"]};
  assert.deepEqual(marketSnapshot({...feed, fx}).fx, fx);
  for (const wrong of [
    {settlement:true}, {settlement:0}, {settlement:undefined},
    {price:{satsPerQbq:1250,confidence:85}}, {price:0}, {price:undefined},
    {orders:[row]}, {orders:null}, {orders:undefined},
    {trades:[{...row,taker,at}]}, {trades:{}}, {trades:undefined}
  ]) assert.throws(() => marketSnapshot({...feed, fx, ...wrong}), /Invalid market response/);
});

test("only unexpired active requests appear in both the book and activity", () => {
  const matched = {...row, id:"2".repeat(64), state:"matched", taker};
  const cancelled = {...row, id:"3".repeat(64), state:"cancelled"};
  const expired = {...row, id:"4".repeat(64), state:"expired", created:at-600, expires:at};
  const activity = [row, matched, cancelled, expired];
  const requests = [matched, row];
  const result = marketSnapshot({...feed, requests, activity});
  assert.equal(result.all.size, 4);
  assert.equal(result.all.get(matched.id).taker, taker);
  assert.equal(marketSnapshot({...feed, requests:[], activity:[expired,cancelled]}).all.size, 2);
  for (const bad of [
    {requests:[row]}, {requests:[row,row]}, {activity:[row]}, {activity:[...activity,row]},
    {requests:[...requests,cancelled]}, {requests:[...requests,expired]},
    {requests:[{...row,maker_online_until:at+30},matched]},
    {activity:[...activity,{...row,id:"5".repeat(64),state:"expired"}]},
    {time:row.expires}, {time:at-91}
  ]) assert.throws(() => marketSnapshot({...feed, requests, activity, ...bad}), /Invalid market response/);
});

test("exact integer amounts and canonical public links", () => {
  assert.equal(parseUnits("0.001", 100000), 100000);
  assert.equal(parseUnits("0.00002000", 2000), 2000);
  assert.equal(decimal(parseUnits("20999999.99999999", 2000)), "20999999.99999999");
  for (const input of ["0.00001999", "0.123456789", "-1", "+3", "2E4", ".2", "21000000.00000001"]) {
    assert.equal(parseUnits(input, 2000), null);
  }
  assert.equal(lookupId(link(row.id)), row.id);
  assert.equal(link(row.id), "https://qubiqoin.com/exchange/#" + row.id);
  assert.equal(lookupId("https://qubiqoin.com/echange/#" + row.id), row.id);
  assert.equal(lookupId("https://qubiqoin.com/exxchange/#" + row.id), null);
  assert.equal(lookupId(link(row.id).replace(".com", ".com.invalid")), null);
  assert.equal(lookupId(row.id + "0"), null);
});

test("the buy side prioritizes lower prices and the sell side higher prices", () => {
  const rows = [row, {...row, state:"expired"}, {...row, expires:at}, {...row, qbq_qubits:200_000_000},
    {...row, side:"buy", btc_sats:5000}, {...row, side:"buy", btc_sats:6000}];
  assert.deepEqual(book(rows, "buy", at), [rows[3], row]);
  assert.deepEqual(book(rows, "sell", at), [rows[5], rows[4]]);
});

test("only the maker or matched taker can cancel and the full terms are retained", () => {
  const matched = {...row, state:"matched", taker};
  assert.ok(allowed("match", row, taker, at));
  assert.ok(mine(matched, taker));
  assert.ok(allowed("cancel", matched, taker, at));
  assert.ok(allowed("cancel", row, maker, at));
  assert.ok(!allowed("match", row, maker, at));
  assert.ok(!allowed("cancel", row, taker, at));
  assert.ok(!allowed("match", matched, taker, at));
  assert.ok(!allowed("match", row, taker, row.expires));
  const request = action("match", row);
  for (const key of ["side","id","qbq_qubits","btc_sats","expires"]) assert.equal(request[key], row[key]);
  assert.match(request.nonce, /^[a-f0-9]{32}$/);
});

test("every expiry preset maps to seconds, with no implicit numeric conversions", () => {
  assert.deepEqual(REQUEST_HOURS, [1, 6, 12, 24, 72, 168, 336, 720]);
  for (const hours of REQUEST_HOURS) {
    assert.equal(requestLifetime(hours), hours * 3600);
    assert.equal(requestLifetime(String(hours)), hours * 3600);
  }
  for (const value of [null, true, [], {}, Infinity, 0, 721, "01", "1e0", " 24", "720.0", "721"])
    assert.equal(requestLifetime(value), null);
});

test("request lifetime bounds match the signed wire protocol", () => {
  for (const lifetime of [600, 86400, 30 * 86400, 599, 30 * 86400 + 1, 3600.1, NaN]) {
    const draft = {...row, expires:at + lifetime};
    const data = {...feed, requests:[draft], activity:[draft]};
    const ok = [600, 86400, 30 * 86400].includes(lifetime);
    assert.equal(allowed("publish", draft, maker, at), ok);
    assert.equal(allowed("match", draft, taker, at), ok);
    if (ok) assert.deepEqual(marketSnapshot(data).all.get(draft.id), draft);
    else assert.throws(() => marketSnapshot(data));
  }
  assert.ok(!allowed("publish", {...row, expires:String(row.expires)}, maker, at));
  assert.ok(!allowed("match", {...row, created:at + 91}, taker, at));
});

test("long requests expire on the exact second and cannot be extended by a match", () => {
  const draft = {...row, expires:at + 30 * 86400};
  assert.equal(action("match", draft).expires, draft.expires);
  assert.equal(action("cancel", draft).expires, draft.expires);
  assert.equal(allowed("match", draft, taker, draft.expires - 1), true);
  assert.equal(allowed("match", draft, taker, draft.expires), false);
  assert.equal(allowed("cancel", draft, maker, draft.expires), false);
  assert.equal(suggest([draft], taker, "buy", "QBQ", row.qbq_qubits, draft.expires).available, 0);
});
