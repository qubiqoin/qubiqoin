/* The live heartbeat of the sites: one request for the chain tip at a time, and the rules that
   decide what a page fetches again when the tip moves.

   site.js runs one heartbeat per page. It asks GET /v1/info (the cheapest route of the API, in its
   "read" class) every `base` milliseconds while the tab is visible, stops while it is hidden and
   asks once at once when it comes back. A failed answer lengthens the pause: 15 s, 30 s, 1 min,
   2 min, 4 min, at most 5 min, with 10 % of jitter so that many open tabs do not ask together,
   and at least 30 s after the DNA answered "busy" (429). The heartbeat never has two requests in
   flight. Each answer is compared with the previous one (diffTip), and pages fetch again only
   what that change can have changed (refetch): a transaction page asks for its transaction when a
   block arrives, not on every beat.

   Nothing here touches the DOM or starts a timer at import: the tests drive it with their own clock. */

export const BASE_MS = 15000;
export const SLOW_MS = 30000;
export const MAX_MS = 300000;
export const BUSY_MIN_MS = 30000;
/* After this many failures in a row the indicator says "offline" instead of "reconnecting". */
export const OFFLINE_AFTER = 3;
/* A confirmed transaction or block with at least this many confirmations is fetched again only
   every REFRESH_EVERY blocks (or at once on a reorganisation); in between, its confirmation count
   follows the tip, which is exact for a block of the main chain. */
export const DEEP = 10;
export const REFRESH_EVERY = 10;

const HASH = /^[0-9a-f]{64}$/;

/* The part of /v1/info that says whether anything changed. null for an answer without a height. */
export function tipOf(info) {
  if (!info || typeof info !== "object" || !Number.isSafeInteger(info.height) || info.height < 0) return null;
  const pool = info.mempool && typeof info.mempool === "object" ? info.mempool : null;
  return {
    height: info.height,
    hash: typeof info.tip === "string" && HASH.test(info.tip) ? info.tip : null,
    pool: pool && Number.isSafeInteger(pool.count) && pool.count >= 0 ? pool.count : null,
    poolBytes: pool && Number.isSafeInteger(pool.bytes) && pool.bytes >= 0 ? pool.bytes : null,
  };
}

/* What changed between two tips.
     first   there was no previous tip: nothing is "new" yet (no pulse, no highlight)
     tip     the tip block changed (a new block, or another block at the top)
     blocks  how many blocks the height grew by (0 when it did not grow)
     reorg   the tip was replaced: the same height with another hash, or a lower height
     pool    the mempool count or size changed
     newTxs  how many more transactions wait than before; counted only when no block arrived,
             because a block takes transactions out and the count then says nothing about arrivals */
export function diffTip(prev, next) {
  const none = { first: false, tip: false, blocks: 0, reorg: false, pool: false, newTxs: 0 };
  if (!next) return none;
  if (!prev) return { ...none, first: true };
  const hashChanged = !!(prev.hash && next.hash && prev.hash !== next.hash);
  const blocks = Math.max(0, next.height - prev.height);
  const reorg = next.height < prev.height || (next.height === prev.height && hashChanged);
  const tip = blocks > 0 || reorg || hashChanged;
  const pool = next.pool !== prev.pool || next.poolBytes !== prev.poolBytes;
  const newTxs = !tip && pool && next.pool !== null && prev.pool !== null ? Math.max(0, next.pool - prev.pool) : 0;
  return { first: false, tip, blocks, reorg, pool, newTxs };
}

/* The pause before the next request. `random` returns [0, 1). */
export function nextDelay({ failures = 0, base = BASE_MS, max = MAX_MS, busy = false, busyMin = BUSY_MIN_MS, random = Math.random } = {}) {
  let d = failures > 0 ? base * Math.pow(2, Math.min(failures, 16)) : base;
  if (busy) d = Math.max(d, busyMin);
  d = Math.min(max, d);
  return Math.round(Math.min(max, d * (0.9 + 0.2 * random())));
}

/* The heartbeat. All side effects are injected:
     fetch()           a promise of an api.js result ({ state: "ok", data } or another state); never rejects in
                       practice, and a rejection counts as a failure
     ok(result)        whether the result is a usable tip
     onResult(r, ok)   every answer, good or bad, in order
     onState(s)        { state: "live" | "retrying" | "offline" | "paused", failures, delay } on every change of it,
                       and after every answer (delay is the pause before the next request, or null when paused)
     isHidden()        whether the tab is hidden (no request is made then)
     timers            { setTimeout, clearTimeout }; now(); random()
   Returns { start, wake, poke, stop, state, failures }. */
export function createHeartbeat(opts) {
  const {
    fetch, ok = (r) => r && r.state === "ok", onResult = () => {}, onState = () => {}, isHidden = () => false,
    base = BASE_MS, max = MAX_MS, busyMin = BUSY_MIN_MS, timers = globalThis, now = Date.now, random = Math.random,
  } = opts;
  let timer = null, failures = 0, state = "idle", inFlight = false, lastAt = null, stopped = false, delay = null, planned = base;

  const clear = () => { if (timer !== null) { timers.clearTimeout(timer); timer = null; } };
  const say = (s) => { state = s; onState({ state, failures, delay }); };
  const schedule = (ms) => {
    clear();
    delay = ms;
    timer = timers.setTimeout(() => { timer = null; tick(); }, ms);
  };

  async function tick() {
    if (stopped || inFlight) return;
    clear();
    if (isHidden()) { delay = null; say("paused"); return; }
    inFlight = true;
    let r;
    try { r = await fetch(); } catch (e) { r = { state: "unavailable", reason: "error" }; }
    inFlight = false;
    if (stopped) return;
    lastAt = now();
    const good = !!ok(r);
    failures = good ? 0 : failures + 1;
    onResult(r, good);
    planned = nextDelay({ failures, base, max, busy: !good && !!r && r.reason === "busy", busyMin, random });
    if (isHidden()) { delay = null; say("paused"); return; }
    schedule(planned);
    say(good ? "live" : failures >= OFFLINE_AFTER ? "offline" : "retrying");
  }

  return {
    start() { stopped = false; return tick(); },
    /* The tab became visible (or hidden). Visible again: ask at once when the pause planned after the
       last answer is over, otherwise wait for the rest of it, so switching tabs never shortens a backoff. */
    wake() {
      if (stopped) return;
      if (isHidden()) { clear(); delay = null; say("paused"); return; }
      if (inFlight) return;
      const since = lastAt === null ? Infinity : now() - lastAt;
      if (since >= planned) { tick(); return; }
      schedule(planned - since);
      say(failures === 0 ? "live" : failures >= OFFLINE_AFTER ? "offline" : "retrying");
    },
    /* Ask now (the network came back, or the visitor pressed "try again"). The backoff is kept:
       a failure right after a poke still waits as long as the previous one did. */
    poke() { if (!stopped) tick(); },
    stop() { stopped = true; clear(); },
    get state() { return state; },
    get failures() { return failures; },
  };
}

/* Which explorer views follow the tip, and on which change.
     route   "home", "blocks", "block", "tx", "address" (others never refresh by themselves)
     arg     the route's argument ("" for the newest page of the block list)
     change  a diffTip result
     ctx     { pending: the transaction on screen waits in the mempool or was not found,
               sinceLast: milliseconds since this view was last refreshed by the heartbeat }
   Returns false, or "tip" / "pool" for what triggered it (a view may fetch less on "pool"). */
export function refreshOn(route, arg, change, ctx = {}) {
  if (!change || change.first) return false;
  const since = Number.isFinite(ctx.sinceLast) ? ctx.sinceLast : Infinity;
  if (change.tip) {
    if (route === "home" || route === "block" || route === "tx" || route === "address") return "tip";
    if (route === "blocks" && !arg) return "tip";
    return false;
  }
  if (change.pool) {
    if (route === "home") return "pool";
    if (route === "tx" && ctx.pending) return "pool";
    if (route === "address" && since >= 30000) return "pool";
  }
  return false;
}

/* Whether a transaction or block must be fetched again after the tip moved, or whether its
   confirmations can follow the tip. `fetchedAt` is the tip height when it was last fetched. */
export function mustFetch({ confirmed, confirmations, fetchedAt, height, reorg }) {
  if (reorg || !confirmed || !Number.isSafeInteger(confirmations) || !Number.isSafeInteger(fetchedAt) || !Number.isSafeInteger(height)) return true;
  if (confirmations < DEEP) return true;
  return height - fetchedAt >= REFRESH_EVERY;
}

/* The confirmations of a main-chain block (or of a transaction in it) at the current tip: what the
   DNA said, or more when the tip has grown since; never fewer. */
export function confirmationsAt(given, blockHeight, tipHeight) {
  const g = Number.isSafeInteger(given) && given >= 0 ? given : null;
  if (!Number.isSafeInteger(blockHeight) || !Number.isSafeInteger(tipHeight) || tipHeight < blockHeight) return g;
  const at = tipHeight - blockHeight + 1;
  return g === null ? at : Math.max(g, at);
}
