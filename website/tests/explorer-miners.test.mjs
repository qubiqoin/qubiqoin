import test from "node:test";
import assert from "node:assert/strict";

// Exercise the actual hash router with an isolated public API fixture.
const view = { innerHTML: "", addEventListener() {} };
const listeners = {};
const asked = [];
globalThis.document = { getElementById: id => id === "view" ? view : null };
globalThis.window = { addEventListener: (key, fn) => { listeners[key] = fn; } };
globalThis.location = { hash: "#/miners", search: "" };
const address = c => "qbq1" + c.repeat(40);
const block = (height, c) => ({ height, time: 1800000000 + height, miner: address(c), shares: 500 });
globalThis.fetch = async url => {
  const path = new URL(url).pathname + new URL(url).search;
  asked.push(path);
  const limit = Number(new URL(url).searchParams.get("limit"));
  const blocks = Array.from({ length: limit }, (_, i) => block(limit - i, "qpzry9"[i % 6]));
  const body = path === "/v1/info" ? { network: "devnet", height: 200, mode: "full" }
    : path === "/v1/mempool" ? { count: 0, txs: [] } : { blocks };
  return { status: 200, json: async () => body };
};
const { rankMiners } = await import("../shared/explorer.js");
const open = async route => {
  location.hash = route;
  listeners.hashchange();
  await new Promise(resolve => setImmediate(resolve));
  return view.innerHTML;
};

test("rank by headers found, breaking ties by most recent height and skipping genesis", () => {
  const blocks = [block(5,"p"), block(4,"q"), block(3,"q"), block(2,"p"), block(1,"z"), { height: 0 }];
  const { rows, total } = rankMiners(blocks);
  assert.equal(total, 5);
  assert.deepEqual(rows.map(x => [x.address, x.count, x.height]), [
    [address("p"), 2, 5], [address("q"), 2, 4], [address("z"), 1, 1],
  ]);
  assert.equal(rows[0].time, blocks[0].time);
  assert.deepEqual(rankMiners([{ height: 0 }]), { rows: [], total: 0 });
});

test("malformed rows, duplicates and gaps cannot distort the leaderboard", () => {
  const b = block(6, "p");
  for (const bad of [null, [null], [b, b], [b, block(4, "q")], [{...b, miner: "<script>"}], [{...b, height: -1}]]) {
    assert.equal(rankMiners(bad), null);
  }
  assert.equal(rankMiners([b,block(5,"p")], 1), null);
});

test("the overview and full view share a snapshot, windows are allowlisted and addresses are linked", async () => {
  const overview = await open("#/");
  assert.equal(overview.match(/class="ex-rank /g).length, 5);
  assert.match(overview, /Other addresses/);
  assert.match(overview, /href="#\/address\/qbq1q+"/);
  assert.match(overview, /href="#\/block\/100"/);
  assert.match(overview, /Devnet data/);
  for (const n of [25, 100, 200]) {
    const full = await open("#/miners/" + n);
    assert.equal(full.match(/class="ex-rank /g).length, 6);
    assert.ok(full.includes("Last " + n + " blocks"));
  }
  await open("#/miners/999999");
  assert.deepEqual(asked.filter(p => p.startsWith("/v1/blocks")), [
    "/v1/blocks?limit=100", "/v1/blocks?limit=25", "/v1/blocks?limit=200"
  ]);
});
