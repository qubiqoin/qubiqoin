// Every state of the price card, derived from API answers. Run: node --test "website/tests/*.test.mjs"
import test from "node:test";
import assert from "node:assert/strict";
import { derivePrice } from "../shared/price-state.js";

const NOW = 1_800_000_000_000;
const ok = (market) => ({ state: "ok", data: { market } });
const fx = { state: "ok", data: { USD: 100_000, time: 1_799_999_000 } };
const noFx = { state: "unavailable", reason: "http", status: 503 };
const base = { market_status: "reliable", reference_price: 12_345, confidence_score: 82, price_time: 1_799_999_700, verified_trades: 41, best_bid: 12_000, best_ask: 12_600 };

test("sufficient verified trades: price, freshness and confidence", () => {
  const s = derivePrice(ok(base), fx, { now: NOW, launched: true });
  assert.equal(s.state, "sufficient");
  assert.equal(s.satPerQbq, 12_345);
  assert.equal(s.ageSecs, 300);
  assert.equal(s.confidence, 82);
  assert.equal(s.status, "reliable");
  assert.equal(s.fx, "ok");
  assert.ok(Math.abs(s.usdPerQbq - 12.345) < 1e-9);
  assert.equal(s.usable, true);
});

test("low liquidity still shows the price with its label, but is not used to value mining", () => {
  const s = derivePrice(ok({ ...base, market_status: "low_liquidity", confidence_score: 22 }), fx, { now: NOW });
  assert.equal(s.state, "sufficient");
  assert.equal(s.usable, false);
});

test("price forming: no verified trades yet", () => {
  const s = derivePrice(ok({ market_status: "unavailable", reference_price: null, verified_trades: 0, best_bid: null, best_ask: null }), fx, { now: NOW });
  assert.equal(s.state, "forming");
  assert.equal(s.detail, "none");
  assert.equal(s.satPerQbq, null);
  assert.equal(s.usable, false);
});

test("price forming: insufficient verified trades", () => {
  const s = derivePrice(ok({ market_status: "insufficient", reference_price: null, verified_trades: 2 }), fx, { now: NOW });
  assert.equal(s.state, "forming");
  assert.equal(s.detail, "insufficient");
  assert.equal(s.verifiedTrades, 2);
});

test("before the swap board exists: price forming, no verified trades", () => {
  assert.deepEqual(pick(derivePrice({ state: "not_found", status: 404 }, noFx, { launched: true })), { state: "forming", detail: "none", reason: "no_board" });
  assert.deepEqual(pick(derivePrice({ state: "unsupported", status: 501 }, noFx, { launched: false })), { state: "forming", detail: "none", reason: "no_board" });
  assert.deepEqual(pick(derivePrice({ state: "unavailable", reason: "network" }, noFx, { launched: false })), { state: "forming", detail: "none", reason: "prelaunch" });
});

test("market data unavailable: after launch, silence is not a price and not 'forming'", () => {
  for (const m of [{ state: "unavailable", reason: "network" }, { state: "unavailable", reason: "http", status: 503 }, { state: "invalid", status: 400 }]) {
    const s = derivePrice(m, fx, { launched: true });
    assert.equal(s.state, "unavailable");
    assert.equal(s.satPerQbq, null);
    assert.equal(s.usable, false);
  }
  assert.equal(derivePrice({ state: "ok", data: null }, fx, { launched: true }).state, "unavailable");
});

test("stale: the value with its timestamp and a stale state, never usable", () => {
  const s = derivePrice(ok({ ...base, market_status: "stale", price_time: 1_799_900_000 }), fx, { now: NOW });
  assert.equal(s.state, "stale");
  assert.equal(s.satPerQbq, 12_345);
  assert.equal(s.priceTime, 1_799_900_000);
  assert.equal(s.ageSecs, 100_000);
  assert.equal(s.usable, false);
});

test("BTC/USD conversion unavailable while the native price exists", () => {
  const s = derivePrice(ok(base), noFx, { now: NOW });
  assert.equal(s.state, "sufficient");
  assert.equal(s.satPerQbq, 12_345);
  assert.equal(s.fx, "unavailable");
  assert.equal(s.usdPerQbq, null);
  assert.equal(s.usable, true, "the BTC value is still valid");
  for (const bad of [{ state: "ok", data: { USD: 0 } }, { state: "ok", data: { USD: "100000" } }, { state: "ok", data: { USD: NaN } }, { state: "ok", data: {} }]) {
    assert.equal(derivePrice(ok(base), bad, { now: NOW }).fx, "unavailable");
  }
});

test("best bid and ask without a reference price are never promoted to a price", () => {
  const s = derivePrice(ok({ market_status: "insufficient", reference_price: null, verified_trades: 1, best_bid: 11_000, best_ask: 13_000 }), fx, { now: NOW });
  assert.equal(s.state, "bidask");
  assert.equal(s.satPerQbq, null);
  assert.equal(s.usdPerQbq, null);
  assert.equal(s.bestBid, 11_000);
  assert.equal(s.bestAsk, 13_000);
  assert.equal(s.usable, false);
  const one = derivePrice(ok({ market_status: "unavailable", best_ask: 13_000 }), fx, { now: NOW });
  assert.equal(one.state, "bidask");
  assert.equal(one.bestBid, null);
});

test("hostile or malformed numbers are refused", () => {
  for (const price of [-5, 0, 1.5, "12345", NaN, Infinity, 2 ** 60, null, {}]) {
    const s = derivePrice(ok({ ...base, reference_price: price, best_bid: null, best_ask: null, verified_trades: 0 }), fx, { now: NOW });
    assert.notEqual(s.state, "sufficient", "price " + String(price));
    assert.equal(s.satPerQbq, null);
  }
  const s = derivePrice(ok({ ...base, confidence_score: 900, verified_trades: -3, price_time: "yesterday" }), fx, { now: NOW });
  assert.equal(s.confidence, null);
  assert.equal(s.verifiedTrades, null);
  assert.equal(s.ageSecs, null);
  assert.equal(derivePrice(ok({ ...base, market_status: "<img>" }), fx, { now: NOW }).state, "bidask", "an unknown status carries no price");
});

test("loading is a state of its own", () => {
  assert.equal(derivePrice(null, null, {}).state, "loading");
  assert.equal(derivePrice({ state: "loading" }, null, {}).state, "loading");
});

function pick(s) { return { state: s.state, detail: s.detail, reason: s.reason }; }
