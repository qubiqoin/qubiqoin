// Supply-chain audit of 2026-12-04 (docs/audit/2026-12-04-supply-chain.md): the explorer and the
// shared data layer against a malicious or compromised API.
//
//   node --test "website/tests/*.test.mjs"                       properties that hold; findings are skipped
//   QBQ_AUDIT_DEFECTS=1 node --test website/tests/audit_api_robustness.test.mjs
//                                                                also runs the findings, which fail today
//
// The explorer is loaded as it is, against a stand-in for the few browser objects it touches
// (no DOM library: the page writes markup through one sink, setHTML, and the tests read the
// string it wrote). fetch is replaced by a table of answers; nothing leaves this process.
import test from "node:test";
import assert from "node:assert/strict";

const DEFECTS = process.env.QBQ_AUDIT_DEFECTS === "1";
const finding = (id, text) => (DEFECTS ? {} : { skip: `${id}: ${text}` });

// ---- the browser, as far as explorer.js and api.js use it
const view = { innerHTML: "", addEventListener() {}, scrollIntoView() {} };
const listeners = {};
globalThis.document = { getElementById: (id) => (id === "view" ? view : null), title: "", hidden: false };
globalThis.window = { addEventListener: (name, fn) => { listeners[name] = fn; } };
globalThis.location = { hash: "", search: "", pathname: "/explorer/" };
globalThis.history = { replaceState() {} };
globalThis.setInterval = () => 0;           // the explorer's 30 s refresh would keep this process alive

// ---- the API: path -> answer. A function is called with the fetch options.
const answers = new Map();
const asked = [];
globalThis.fetch = async (url, options) => {
  const path = String(url).replace(/^https?:\/\/[^/]+/, "");
  asked.push(path);
  const answer = answers.has(path) ? answers.get(path) : { status: 404, body: { error: { code: "not_found" } } };
  if (typeof answer === "function") return answer(options);
  return { status: answer.status ?? 200, json: async () => answer.body };
};
const ok = (body) => ({ status: 200, body });

const { get } = await import("../shared/api.js");
await import("../shared/explorer.js");
await new Promise((r) => setTimeout(r, 50));    // the first paint of the home view

const BUSY = 'aria-busy="true"';
async function open(hash) {
  location.hash = hash;
  listeners.hashchange();
  const until = Date.now() + 1500;
  while (Date.now() < until) {
    await new Promise((r) => setTimeout(r, 10));
    if (!view.innerHTML.includes(BUSY)) break;
  }
  return view.innerHTML;
}

// ---- hostile text: what an attacker would put into a name, a user agent, a state, a DATA payload
const X = `"><img src=x onerror=alert(1)><script>alert(1)</script><a href='javascript:alert(1)'>x</a>\`\${alert(1)}`;
const hex = (s) => Buffer.from(s, "latin1").toString("hex");
const HASH = "ab".repeat(32);
const ADDR = "qbq1" + "q".repeat(40);

const TAGS = new Set(["div", "span", "a", "table", "thead", "tbody", "tr", "th", "td", "h2", "h3", "h4", "p", "dl", "dt", "dd", "section",
  "code", "br", "b", "em", "button", "nav", "svg", "text", "line", "path", "g", "circle", "title", "caption"]);
const ATTRS = /^(class|href|title|id|type|role|scope|tabindex|viewBox|x|y|x1|x2|y1|y2|d|r|cx|cy|text-anchor|data-[a-z-]+|aria-[a-z-]+)$/;

/* Every "<" in the markup opens or closes a tag the templates use, with quoted attributes from
   a fixed set, and every link stays inside the site. Returns the number of tags checked. */
function assertOnlyTemplateMarkup(markup, where) {
  const tag = /<\/?([A-Za-z][A-Za-z0-9]*)((?:\s+[A-Za-z][A-Za-z0-9-]*(?:="[^"<>]*")?)*)\s*\/?>/g;
  let count = 0;
  const rest = markup.replace(tag, (all, name, attrs) => {
    count += 1;
    assert.ok(TAGS.has(name), `${where}: unexpected element <${name}>`);
    for (const m of attrs.matchAll(/\s+([A-Za-z][A-Za-z0-9-]*)(?:="([^"]*)")?/g)) {
      assert.match(m[1], ATTRS, `${where}: unexpected attribute ${m[1]} on <${name}>`);
      if (m[1] === "href") assert.match(m[2], /^(#\/|\/)[A-Za-z0-9/#._-]*$/, `${where}: a link leaves the site: ${m[2]}`);
    }
    return "";
  });
  assert.ok(!/[<>]/.test(rest), `${where}: markup outside a template tag: ${rest.slice(Math.max(0, rest.search(/[<>]/) - 40), rest.search(/[<>]/) + 60)}`);
  return count;
}

test("audit: hostile text from the API is shown as text on every explorer view", async () => {
  answers.set("/v1/info", ok({ network: X, height: X, hashrate: X, difficulty: X, block_time_avg: X, issued: X, pool: X, subsidy: X, synced: X, mempool: { count: X, bytes: X } }));
  answers.set("/v1/blocks?limit=100", ok({ items: [{ height: X, hash: X, timestamp: X, txs: [X], shares: X, share_miners: X, fees: X, size: X }, { height: 7, hash: HASH, txs: X }] }));
  answers.set("/v1/mempool", ok({ count: X, bytes: X, txs: [{ txid: X, fee: X, size: X, inputs: X, outputs: [X] }] }));
  answers.set("/v1/tx/" + HASH, ok({
    txid: X, wtxid: X, status: X, height: X, block: X, size: X, fee: X, confirmations: X, in_main_chain: X, time: X, spender_index: X,
    inputs: [{ kind: X, txid: X, index: X, address: X, value: X, branch: X, signers: X }, { kind: "reward", txid: X, index: X }, { txid: HASH, index: X, address: "javascript:alert(1)" }],
    outputs: [
      { index: X, kind: "name", name: X, op: X, address: X, target: "javascript:alert(1)", value: X, spent_by: X, spent: X, salt: X },
      { index: 1, kind: "data", data: hex("<script>alert(1)</script>") },
      { index: 2, kind: X, address: X, value: X, spent_by: HASH, spent: true },
      { index: 3, kind: "constructor", address: ADDR, op: "__proto__" },
      { index: 4, kind: "name_commit", address: X, value: X, commit_hash: X, spent: false, spent_by: X },
    ],
  }));
  answers.set("/v1/block/5", ok({
    height: X, hash: X, timestamp: X, confirmations: X, prev: X, miner: X, difficulty: X, nonce: X, version: X, size: X, work: X, in_main_chain: X,
    tx_root: X, witness_root: X, share_root: X, mmr_root: X, filter_hash: X, payout_digest: X, subsidy: X, fees: X, pool_after: X, shares: X, share_miners: X,
    payouts: [{ index: X, address: X, value: X, outpoint: X }, { outpoint: { txid: X, index: X } }],
    txs: [{ txid: X, inputs: X, outputs: X, fee: X, size: X }],
  }));
  answers.set("/v1/address/" + ADDR, ok({ balance: { confirmed: X, immature: X, unconfirmed: X }, tx_count: X, first_seen_height: X, commitment: X, utxo_count: X, names: X,
    mining: { unpaid: X, since: X, next_payout_height: X, estimated_share_ppm: X, recent_shares: X, recent_blocks: X } }));
  answers.set("/v1/address/" + ADDR + "/utxos?limit=50", ok({ items: [{ txid: X, index: X, value: X, kind: X, height: X, reward: X }, { txid: HASH, index: 0, kind: "toString" }], next: X }));
  answers.set("/v1/address/" + ADDR + "/txs?limit=50", ok({ items: [{ txid: X, height: X, block: X, time: X, received: X, sent: X }], next: X }));
  answers.set("/v1/name/evil", ok({ state: X, owner: X, target: X, registered: X, expiry: X, outpoint: X, fee_to_register: X, registrable: X, grace_end: X, updated_height: X }));
  answers.set("/v1/name/evil/history", ok({ items: [{ height: X, op: X, txid: X, owner: X, target: X }], next: X }));
  answers.set("/v1/richlist?limit=100", ok({ items: [{ rank: X, address: X, balance: X, share_ppm: X }] }));
  answers.set("/v1/peers", ok({ count: X, inbound: X, outbound: X, items: [{ id: X, direction: X, height: X, user_agent: X, capabilities: [X, X], connected_for: X, latency_ms: X }] }));
  answers.set("/v1/netmap", ok({ geography: "country", geography_attribution: X, countries: [{ country: X, lat: X, lon: X, nodes: X }, { country: "DE", lat: 51, lon: 10, nodes: 2 }],
    nodes: [{ kind: X, version: X, state: X }, { kind: "constructor", version: "__proto__", state: "hasOwnProperty" }] }));
  answers.set("/v1/health", ok({ status: X, thresholds: { [X]: 1, top1_share_alert_ppm: X }, top1_share_ppm: X, top3_share_ppm: X, versions: { [X]: 3 },
    seeds: { configured: X, state: X, resolutions: X, answers: X }, block_time_window: X,
    hashrate: X, hashrate_change_24h_ppm: X, block_time_avg: X, reorgs_24h: { count: X, max_depth: X }, nodes_observed: X }));

  let checked = 0;
  for (const hash of ["#/", "#/tx/" + HASH, "#/block/5", "#/address/" + ADDR, "#/name/evil", "#/richlist", "#/dna", "#/security"]) {
    const markup = await open(hash);
    assert.ok(!markup.includes(BUSY), `${hash}: the view is still loading`);
    assert.ok(!/Network data unavailable|Not found|Not a valid request/.test(markup), `${hash}: the crafted answer was not rendered`);
    checked += assertOnlyTemplateMarkup(markup, hash);
    assert.ok(!document.title.includes("<img"), "the title is text");
  }
  assert.ok(checked > 300, `only ${checked} tags were checked`);
  // The payload did arrive, as text.
  assert.ok((await open("#/tx/" + HASH)).includes("&lt;img src=x onerror=alert(1)&gt;"));
});

test("audit: a route taken from the address bar is validated before it reaches the API", async () => {
  const before = asked.length;
  for (const hash of ["#/tx/" + encodeURIComponent("../../v1/admin"), "#/block/..%2f..%2fx", "#/address/" + encodeURIComponent(X), "#/name/" + encodeURIComponent(X),
    "#/tx/" + HASH.toUpperCase().replace("AB", "<s"), "#/block/-1"]) {
    const markup = await open(hash);
    assert.match(markup, /Not a valid request/, hash);
    assertOnlyTemplateMarkup(markup, hash);
  }
  assert.deepEqual(asked.slice(before), [], "no request was made for an identifier that is not valid");
});

// QBQ-S-15 (a): the request timer is cleared as soon as the response headers arrive, so a
// server that sends headers and then stalls the body holds the request, and every later
// request for the same path, for ever. api.js promises "Never throws, never hangs".
test("audit: a response whose body never arrives ends as 'unavailable'", finding("QBQ-S-15", "the 8 s timeout covers the headers only; a stalled body hangs the view for ever"), async () => {
  answers.set("/v1/audit-stalled-body", (options) => ({
    status: 200,
    json: () => new Promise((resolve, reject) => options.signal.addEventListener("abort", () => reject(new Error("aborted")))),
  }));
  const result = await Promise.race([
    get("/v1/audit-stalled-body", { timeout: 100 }),
    new Promise((r) => setTimeout(() => r({ state: "STILL PENDING after ten times the timeout" }), 1000)),
  ]);
  assert.equal(result.state, "unavailable");
});

// QBQ-S-15 (b): answers that are valid JSON but not what the views expect throw inside the
// view (a BigInt division by zero, a property of null, a date out of range). The exception is
// not caught, so the view keeps its loading skeleton and never reaches one of the four states
// the explorer promises.
test("audit: a malformed answer leaves the loading state", finding("QBQ-S-15", "a crafted answer makes a view throw and stay on its loading skeleton"), async () => {
  const crashes = [];
  const onRejection = (e) => crashes.push(String(e));
  process.on("unhandledRejection", onRejection);
  const tx = "cd".repeat(32);
  answers.set("/v1/tx/" + tx, ok({ txid: tx, size: 0.4, fee: 1, inputs: [], outputs: [] }));          // BigInt(Math.round(0.4)) is 0n
  answers.set("/v1/block/6", ok({ height: 6, payouts: [null], txs: [] }));                              // p.index of null
  answers.set("/v1/stats?range=24h", ok({ points: [{ time: 1e18, hashrate: 1 }, { time: 2e18, hashrate: 2 }] }));   // new Date(1e21).toISOString()
  answers.set("/v1/shares", ok({}));
  const stuck = [];
  for (const hash of ["#/tx/" + tx, "#/block/6", "#/mining"]) {
    const markup = await open(hash);
    if (markup.includes(BUSY)) stuck.push(hash);
  }
  await new Promise((r) => setTimeout(r, 20));
  process.off("unhandledRejection", onRejection);
  assert.deepEqual({ stuck, crashes }, { stuck: [], crashes: [] });
});
