// The live heartbeat and the rules of what a page fetches again (website/shared/live.js), driven
// by a fake clock: no timer of this process runs, and no request leaves it.
import test from "node:test";
import assert from "node:assert/strict";
import {
  tipOf, diffTip, nextDelay, createHeartbeat, refreshOn, mustFetch, confirmationsAt,
  BASE_MS, MAX_MS, BUSY_MIN_MS, OFFLINE_AFTER, DEEP, REFRESH_EVERY,
} from "../shared/live.js";

const A = "a".repeat(64), B = "b".repeat(64);
const info = (height, tip = A, count = 0, bytes = 0) => ({ height, tip, mempool: { count, bytes } });
const half = () => 0.5;     // no jitter: nextDelay multiplies by exactly 1

/* ---- a clock and timers under the test's control */
function fakeClock() {
  let now = 0, id = 0;
  const queue = [];
  return {
    now: () => now,
    timers: {
      setTimeout(fn, ms) { const t = { id: ++id, at: now + ms, fn }; queue.push(t); return t.id; },
      clearTimeout(i) { const k = queue.findIndex((t) => t.id === i); if (k >= 0) queue.splice(k, 1); },
    },
    pending: () => queue.map((t) => t.at - now).sort((a, b) => a - b),
    async advance(ms) {
      const end = now + ms;
      for (;;) {
        queue.sort((a, b) => a.at - b.at);
        if (!queue.length || queue[0].at > end) break;
        const t = queue.shift();
        now = t.at;
        t.fn();
        await flush();
      }
      now = end;
      await flush();
    },
  };
}
const flush = () => new Promise((r) => setImmediate(r));

function harness(answers, opts = {}) {
  const clock = fakeClock();
  const calls = [], states = [], results = [];
  let hidden = false;
  const hb = createHeartbeat({
    fetch: async () => { calls.push(clock.now()); const a = answers.length > 1 ? answers.shift() : answers[0]; return typeof a === "function" ? a() : a; },
    ok: (r) => r.state === "ok",
    onResult: (r, good) => results.push(good),
    onState: (s) => states.push(s),
    isHidden: () => hidden,
    timers: clock.timers, now: clock.now, random: half, ...opts,
  });
  return { hb, clock, calls, states, results, hide(v) { hidden = v; } };
}
const OK = { state: "ok", data: info(1) };
const DOWN = { state: "unavailable", reason: "network" };
const BUSY = { state: "unavailable", reason: "busy", status: 429 };

test("tipOf keeps height, tip hash and mempool, and refuses an answer without a height", () => {
  assert.deepEqual(tipOf(info(7, A, 3, 900)), { height: 7, hash: A, pool: 3, poolBytes: 900 });
  assert.deepEqual(tipOf({ height: 7, tip: "not a hash" }), { height: 7, hash: null, pool: null, poolBytes: null });
  for (const bad of [null, {}, { height: -1 }, { height: 1.5 }, { height: "7" }, "x"]) assert.equal(tipOf(bad), null);
});

test("diffTip: the first answer is not a change; a higher tip is a new block", () => {
  assert.deepEqual(diffTip(null, tipOf(info(5))), { first: true, tip: false, blocks: 0, reorg: false, pool: false, newTxs: 0 });
  const d = diffTip(tipOf(info(5, A)), tipOf(info(7, B)));
  assert.equal(d.tip, true);
  assert.equal(d.blocks, 2);
  assert.equal(d.reorg, false);
  assert.deepEqual(diffTip(tipOf(info(5)), tipOf(info(5))), { first: false, tip: false, blocks: 0, reorg: false, pool: false, newTxs: 0 });
});

test("diffTip: another block at the same height, or a lower height, is a reorganisation", () => {
  const same = diffTip(tipOf(info(5, A)), tipOf(info(5, B)));
  assert.equal(same.tip, true);
  assert.equal(same.reorg, true);
  assert.equal(same.blocks, 0);
  const lower = diffTip(tipOf(info(6, A)), tipOf(info(5, B)));
  assert.equal(lower.reorg, true);
  assert.equal(lower.tip, true);
  // without hashes, only the height can say something
  assert.equal(diffTip(tipOf({ height: 5 }), tipOf({ height: 5 })).tip, false);
});

test("diffTip: new waiting transactions are counted only when no block arrived", () => {
  const more = diffTip(tipOf(info(5, A, 1, 100)), tipOf(info(5, A, 4, 400)));
  assert.equal(more.pool, true);
  assert.equal(more.newTxs, 3);
  const fewer = diffTip(tipOf(info(5, A, 4, 400)), tipOf(info(5, A, 2, 200)));
  assert.equal(fewer.pool, true);
  assert.equal(fewer.newTxs, 0);
  // a block took transactions and others came: the count says nothing about arrivals
  const block = diffTip(tipOf(info(5, A, 1, 100)), tipOf(info(6, B, 3, 300)));
  assert.equal(block.newTxs, 0);
  // the same count with other transactions (another size) is still a change of the mempool
  assert.equal(diffTip(tipOf(info(5, A, 2, 200)), tipOf(info(5, A, 2, 260))).pool, true);
});

test("nextDelay: the beat, then doubling on failures up to five minutes, at least 30 s after busy", () => {
  assert.equal(nextDelay({ failures: 0, random: half }), BASE_MS);
  assert.deepEqual([1, 2, 3, 4, 5, 6, 40].map((f) => nextDelay({ failures: f, random: half })), [30000, 60000, 120000, 240000, MAX_MS, MAX_MS, MAX_MS]);
  assert.equal(nextDelay({ failures: 1, base: 5000, busy: true, random: half }), BUSY_MIN_MS);
  assert.equal(nextDelay({ failures: 0, base: 30000, random: half }), 30000);
  // jitter: within 10 % either way, and never above the cap
  for (const r of [0, 0.25, 0.999]) {
    const d = nextDelay({ failures: 0, random: () => r });
    assert.ok(d >= BASE_MS * 0.9 && d <= BASE_MS * 1.1, String(d));
    assert.ok(nextDelay({ failures: 9, random: () => r }) <= MAX_MS);
  }
});

test("heartbeat: one request at start, then one per beat, live", async () => {
  const h = harness([OK]);
  await h.hb.start();
  assert.deepEqual(h.calls, [0]);
  assert.equal(h.hb.state, "live");
  assert.deepEqual(h.clock.pending(), [BASE_MS]);
  await h.clock.advance(BASE_MS * 3);
  assert.deepEqual(h.calls, [0, BASE_MS, 2 * BASE_MS, 3 * BASE_MS]);
  assert.equal(h.clock.pending().length, 1, "never more than one timer");
});

test("heartbeat: failures back off, say retrying then offline, and one success resets", async () => {
  const h = harness([DOWN, DOWN, DOWN, DOWN, OK]);
  await h.hb.start();
  assert.equal(h.hb.state, "retrying");
  assert.deepEqual(h.clock.pending(), [30000]);
  await h.clock.advance(30000);
  assert.equal(h.hb.failures, 2);
  assert.deepEqual(h.clock.pending(), [60000]);
  await h.clock.advance(60000);
  assert.equal(h.hb.failures, OFFLINE_AFTER);
  assert.equal(h.hb.state, "offline");
  await h.clock.advance(120000);
  await h.clock.advance(240000);
  assert.equal(h.hb.state, "live");
  assert.equal(h.hb.failures, 0);
  assert.deepEqual(h.clock.pending(), [BASE_MS]);
  assert.deepEqual(h.calls, [0, 30000, 90000, 210000, 450000]);
  assert.deepEqual(h.results, [false, false, false, false, true]);
});

test("heartbeat: a busy answer (429) waits at least 30 s even with a short beat", async () => {
  const h = harness([BUSY, OK], { base: 5000 });
  await h.hb.start();
  assert.deepEqual(h.clock.pending(), [BUSY_MIN_MS]);
});

test("heartbeat: nothing is asked while the tab is hidden; coming back asks once, never early", async () => {
  const h = harness([OK]);
  await h.hb.start();
  h.hide(true);
  h.hb.wake();
  assert.equal(h.hb.state, "paused");
  assert.deepEqual(h.clock.pending(), [], "no timer while hidden");
  await h.clock.advance(10 * 60000);
  assert.deepEqual(h.calls, [0], "no request in ten hidden minutes");
  h.hide(false);
  h.hb.wake();
  await flush();
  assert.deepEqual(h.calls, [0, 600000], "one request on return");
  // a quick hide and show inside the beat only waits for the rest of it
  h.hide(true); h.hb.wake(); h.hide(false);
  await h.clock.advance(4000);
  h.hb.wake();
  assert.deepEqual(h.calls, [0, 600000]);
  assert.deepEqual(h.clock.pending(), [BASE_MS - 4000]);
});

test("heartbeat: switching tabs never shortens a backoff", async () => {
  const h = harness([DOWN, DOWN, DOWN]);
  await h.hb.start();
  await h.clock.advance(30000);
  await h.clock.advance(60000);           // three failures: the next try is 2 min away
  assert.deepEqual(h.clock.pending(), [120000]);
  h.hide(true); h.hb.wake();
  await h.clock.advance(20000);
  h.hide(false); h.hb.wake();
  assert.deepEqual(h.clock.pending(), [100000]);
  assert.equal(h.calls.length, 3);
});

test("heartbeat: never two requests in flight; a poke during one is ignored; stop ends it", async () => {
  let release;
  const slow = () => new Promise((r) => { release = () => r(OK); });
  const h = harness([slow, OK]);
  const first = h.hb.start();
  h.hb.poke();
  h.hb.poke();
  assert.equal(h.calls.length, 1);
  release();
  await first;
  h.hb.poke();
  await flush();
  assert.equal(h.calls.length, 2);
  h.hb.stop();
  await h.clock.advance(10 * BASE_MS);
  assert.equal(h.calls.length, 2);
  assert.deepEqual(h.clock.pending(), []);
});

test("heartbeat: a fetch that throws counts as a failure", async () => {
  const h = harness([() => { throw new Error("boom"); }]);
  await h.hb.start();
  assert.equal(h.hb.state, "retrying");
  assert.deepEqual(h.results, [false]);
});

test("refreshOn: which explorer view fetches again, and on what", () => {
  const block = diffTip(tipOf(info(5, A)), tipOf(info(6, B)));
  const pool = diffTip(tipOf(info(5, A, 0)), tipOf(info(5, A, 2, 9)));
  const first = diffTip(null, tipOf(info(5)));
  for (const r of ["home", "block", "tx", "address"]) assert.equal(refreshOn(r, "x", block), "tip", r);
  assert.equal(refreshOn("blocks", "", block), "tip");
  assert.equal(refreshOn("blocks", "1200", block), false, "an older page of the list does not change");
  for (const r of ["richlist", "distribution", "mining", "dna", "security", "name"]) assert.equal(refreshOn(r, "", block), false, r);
  assert.equal(refreshOn("home", "", pool), "pool");
  assert.equal(refreshOn("tx", "x", pool, { pending: true }), "pool", "a waiting transaction looks again when the mempool changes");
  assert.equal(refreshOn("tx", "x", pool, { pending: false }), false);
  assert.equal(refreshOn("address", "x", pool, { sinceLast: 10000 }), false, "at most every 30 s for the mempool");
  assert.equal(refreshOn("address", "x", pool, { sinceLast: 31000 }), "pool");
  assert.equal(refreshOn("block", "x", pool), false);
  for (const r of ["home", "tx", "block"]) assert.equal(refreshOn(r, "x", first), false, "nothing is new on the first answer");
  assert.equal(refreshOn("home", "", null), false);
});

test("mustFetch: shallow or waiting items are asked again; deep ones every few blocks or on a reorg", () => {
  assert.equal(mustFetch({ confirmed: false, confirmations: 0, fetchedAt: 10, height: 11 }), true);
  assert.equal(mustFetch({ confirmed: true, confirmations: DEEP - 1, fetchedAt: 10, height: 11 }), true);
  assert.equal(mustFetch({ confirmed: true, confirmations: DEEP, fetchedAt: 10, height: 11 }), false);
  assert.equal(mustFetch({ confirmed: true, confirmations: 500, fetchedAt: 10, height: 10 + REFRESH_EVERY }), true);
  assert.equal(mustFetch({ confirmed: true, confirmations: 500, fetchedAt: 10, height: 12, reorg: true }), true);
  assert.equal(mustFetch({ confirmed: true, confirmations: 500, fetchedAt: undefined, height: 12 }), true);
});

test("confirmationsAt follows the tip and never goes below what the DNA said", () => {
  assert.equal(confirmationsAt(1, 100, 100), 1);
  assert.equal(confirmationsAt(1, 100, 104), 5);
  assert.equal(confirmationsAt(9, 100, 104), 9, "an answer newer than the tip is kept");
  assert.equal(confirmationsAt(null, 100, 102), 3);
  assert.equal(confirmationsAt(3, null, 102), 3);
  assert.equal(confirmationsAt(3, 100, null), 3);
  assert.equal(confirmationsAt(undefined, 100, 99), null);
});
