// The explorer against the answer shapes of docs/spec/api.md: decimal strings for big integers,
// side-branch blocks, the `spent` field, name states with grace and expiry, public mode, seeds as
// counts and country counts on the network map. Run: node --test "website/tests/*.test.mjs"
//
// Same stand-in for the browser as audit_api_robustness.test.mjs: the page writes markup through
// one sink, and the test reads the string. fetch is a table of answers; nothing leaves this process.
import test from "node:test";
import assert from "node:assert/strict";

const view = { innerHTML: "", addEventListener() {}, scrollIntoView() {} };
const listeners = {};
globalThis.document = { getElementById: (id) => (id === "view" ? view : null), title: "", hidden: false };
globalThis.window = { addEventListener: (name, fn) => { listeners[name] = fn; } };
globalThis.location = { hash: "", search: "", pathname: "/explorer/" };
globalThis.history = { replaceState() {} };
globalThis.setInterval = () => 0;

const answers = new Map();
globalThis.fetch = async (url) => {
  const path = String(url).replace(/^https?:\/\/[^/]+/, "");
  const answer = answers.has(path) ? answers.get(path) : { status: 404, body: { error: { code: "not_found" } } };
  return { status: answer.status ?? 200, json: async () => answer.body };
};
const ok = (body) => ({ status: 200, body });

const { blockTime } = await import("../shared/explorer.js");
await new Promise((r) => setTimeout(r, 50));

async function open(hash) {
  location.hash = hash;
  listeners.hashchange();
  const until = Date.now() + 1500;
  while (Date.now() < until) {
    await new Promise((r) => setTimeout(r, 10));
    if (!view.innerHTML.includes('aria-busy="true"')) break;
  }
  return view.innerHTML.replace(/<[^>]+>/g, " ").replace(/&#39;/g, "'").replace(/\s+/g, " ");
}

const H = (c) => c.repeat(64);
const A = "dqbq1qw8ud268zzz0ku0qwtd2crsjtwpdx4530q8kapxcfs69yuefzdwlsye0eg4";
answers.set("/v1/info", ok({ network: "devnet", mode: "full", capabilities: ["full"], spender_index: false, public_api: true, height: 100, difficulty: "340282366920938463463374607431768211455",
  hashrate: 1.5, block_time_avg: null, block_time_window: 0, issued: 0, pool: 0, subsidy: 500000000, synced: true, mempool: { count: 0, bytes: 0 } }));
const header = { version: 1, height: 97, prev: H("1"), mmr_root: H("2"), tx_root: H("3"), witness_root: H("4"), share_root: H("5"), filter_hash: H("6"), payout_digest: H("7"),
  miner: H("8"), miner_address: A, timestamp: 1796414795, size: 308, shares: 0, share_miners: 0, txs: [], subsidy: 500000000 };

test("a block of a side branch is marked, with no payouts, fees or pool, and its exact 64-bit nonce", async () => {
  answers.set("/v1/block/" + H("e"), ok({ ...header, hash: H("e"), difficulty: "98718089", nonce: "17770428986791297048", work: "3496526834",
    confirmations: 0, in_main_chain: false, payouts: [], fees: null, pool_after: null }));
  const text = await open("#/block/" + H("e"));
  assert.match(text, /Side branch/);
  assert.match(text, /Not on the main chain\./);
  assert.match(text, /In the main chain No/);
  assert.match(text, /17770428986791297048/, "the nonce string, not a rounded double (17770428986791297000)");
  assert.match(text, /98,718,089/);
  assert.match(text, /3,496,526,834/);
  assert.match(text, /payouts are known only for blocks of the main chain/);
  assert.match(text, /not known: the block was never on the main chain/);
  assert.match(text, /Main-chain block at this height/);
  assert.doesNotMatch(text, /Next block/);
});

test("a block of the main chain is not marked", async () => {
  answers.set("/v1/block/97", ok({ ...header, hash: H("f"), difficulty: "200", nonce: "5", work: "600", confirmations: 4, in_main_chain: true, payouts: [], fees: 0, pool_after: 846000695 }));
  const text = await open("#/block/97");
  assert.doesNotMatch(text, /Side branch|Not on the main chain/);
  assert.match(text, /In the main chain Yes/);
  assert.match(text, /Nonce 5 /);
});

test("the spent state of outputs comes from `spent`, also without a spender index", async () => {
  answers.set("/v1/tx/" + H("a"), ok({ txid: H("a"), wtxid: H("b"), size: 37244, fee: 37244, status: "confirmed", in_main_chain: true, height: 90, block: H("c"), time: 1796414795,
    confirmations: 11, spender_index: false, inputs: [{ txid: H("d"), index: 0, value: 100, address: A, kind: "pay", reward: false, branch: 0, signers: 1 }],
    outputs: [
      { index: 0, kind: "pay", value: 50, address: A, name: null, op: null, target: null, salt: null, commit_hash: null, data: null, spent: true, spent_by: null },
      { index: 1, kind: "pay", value: 40, address: A, spent: false, spent_by: H("9") },
      { index: 2, kind: "name_commit", value: 10, address: A, commit_hash: H("7"), spent: false, spent_by: null },
    ] }));
  const text = await open("#/tx/" + H("a"));
  assert.match(text, /spent \(this DNA keeps no index of the spender\)/);
  assert.match(text, /unspent on the chain; spent by .* in the mempool/);
  assert.match(text, /pre-commitment 7777777777…77777777/);
  assert.match(text, /Block time 2026-12-04 /);
  assert.match(text, /of the main chain/);
  assert.match(text, /knows whether an output is spent, not by which transaction/);
});

test("name states: grace with its end, expired with the last record, and whether it can be registered", async () => {
  const rec = { owner: A, target: A, outpoint: H("1") + ":0", registered: 41, updated_height: 44, expiry: 101, grace_end: 121, fee_to_register: 100000000 };
  answers.set("/v1/name/old", ok({ name: "old", state: "expired", registrable: true, ...rec }));
  answers.set("/v1/name/old/history", ok({ name: "old", history: [{ height: 44, txid: H("2"), op: "update", owner: A, target: A }], next: "50" }));
  let text = await open("#/name/old");
  assert.match(text, /Expired/);
  assert.match(text, /anyone can register it again/);
  assert.match(text, /Can be registered now Yes/);
  assert.match(text, /Last owner/);
  assert.match(text, /Last target \(does not resolve\)/);
  assert.match(text, /Grace period ended after block 121/);
  assert.match(text, /Record last written in block 44/);
  assert.match(text, /Fee to register 1 QBQ/);
  assert.match(text, /Showing the newest 50 operations/);
  answers.set("/v1/name/held", ok({ name: "held", state: "grace", registrable: false, ...rec }));
  answers.set("/v1/name/held/history", ok({ name: "held", history: [], next: null }));
  text = await open("#/name/held");
  assert.match(text, /In grace/);
  assert.match(text, /Only the owner can renew until block 121/);
  assert.match(text, /Can be registered now No/);
  assert.match(text, /Fee to renew/);
});

test("public mode: peer counts without a list; seeds as counts; country counts without any DNA tied to a country", async () => {
  answers.set("/v1/peers", ok({ count: 3, inbound: 1, outbound: 2, peers: [] }));
  answers.set("/v1/netmap", ok({ geography: "country", geography_attribution: "IP Geolocation by DB-IP", countries: [{ country: "DE", lat: 51, lon: 10, nodes: 2 }, { country: "XK", lat: null, lon: null, nodes: 1 }],
    nodes: [{ id: H("3").slice(0, 32), kind: "full", capabilities: ["full"], version: "qubiqoind/0.1.0", country: null, lat: null, lon: null, state: "connected", last_seen: 1796414400 }], nodes_total: 4 }));
  let text = await open("#/dna");
  assert.match(text, /3 peers: 1 inbound, 2 outbound\. This DNA serves the public explorer in public mode/);
  assert.match(text, /By country Country DNA counted DE 2 XK 1/);
  assert.match(text, /Country data: IP Geolocation by DB-IP\./);
  answers.set("/v1/peers", ok({ count: 1, inbound: 0, outbound: 1, peers: [{ id: "a9e6352c", direction: "outbound", height: 9, user_agent: "qubiqoind/0.1.0", capabilities: ["full"], connected_for: 0, latency_ms: 140 }] }));
  await new Promise((r) => setTimeout(r, 4100));     // past the data layer's answer cache
  text = await open("#/dna");
  assert.match(text, /at most 140 ms/);
  answers.set("/v1/health", ok({ status: "warning", reasons: [], thresholds: { block_time_min_intervals: 20, concentration_min_blocks: 20, block_time_window_blocks: 90 }, height: 12,
    block_time_avg: null, block_time_window: 10, top1_share_ppm: 1000000, top3_share_ppm: 1000000, versions: {}, peers: 1, nodes_observed: 1, hashrate: 1,
    hashrate_change_24h_ppm: null, reorgs_24h: { count: 0, max_depth: 0 }, seeds: { configured: 2, state: "answering", resolutions: 3, answers: 14 } }));
  text = await open("#/security");
  assert.match(text, /Configured 2 State answering Lookups made 3 Answers received 14/);
  assert.match(text, /The block time is not judged yet: it needs 20 intervals/);
  assert.match(text, /The concentration of work is not judged before block 20/);
  assert.match(text, /Block time judged from 20 intervals/);
});

test("the average block time says what it is over, and nothing below two intervals", () => {
  assert.deepEqual(blockTime(null, 0), { value: "\u2014", sub: "not enough blocks yet" });
  assert.deepEqual(blockTime(61.5, 71), { value: "62 s", sub: "last 71 intervals" });
  assert.deepEqual(blockTime(60, 1), { value: "60 s", sub: "last 1 interval" });
});
