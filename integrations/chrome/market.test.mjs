import test from "node:test";
import assert from "node:assert/strict";
import { action, allowed, book, decimal, fresh, link, lookupId, marketSnapshot, mine, now, parseUnits } from "./market.mjs";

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
