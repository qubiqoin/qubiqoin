/* The state of the QBQ price card, derived from what the market API answered. Pure: no DOM,
   no network. price.js draws it; the calculator asks it whether a value may be shown.
   Tests: node --test "website/tests/*.test.mjs"

   The price is the internal market's reference price: BTC per QBQ, built by the swap board
   only from verified atomic swaps. The board's routes are provisional ("specified with the
   swap module" in docs/spec/api.md). This file reads:

     GET /v1/swap/market -> { market: {
         market_status      "reliable" | "moderate" | "low_liquidity" | "low_confidence"
                            | "stale" | "insufficient" | "unavailable"
         reference_price    satoshi per 1 QBQ (integer) or null
         confidence_score   0..100
         price_time         unix time of the newest verified trade behind the price, or null
         verified_trades    how many verified trades are in the window
         best_bid, best_ask satoshi per 1 QBQ, or null
         bids, asks         counts of open offers } }
     GET /v1/btc-price   -> { USD: number, time: unix }

   States (exactly one):
     "sufficient"   enough verified trades: price + freshness + confidence
     "stale"        a price exists but its newest trade is old: value, timestamp, stale label
     "forming"      no reference price. detail "none": no verified trades yet;
                    detail "insufficient": some, not enough
     "bidask"       no reference price, but a best bid and/or ask exists. They are labelled
                    as bid and ask and are never promoted to a price.
     "unavailable"  the market data could not be read
   and, for the two states that carry a price, fx: "ok" | "unavailable" (BTC/USD missing
   while the native BTC price exists).

   Before the swap board exists the answer is "forming"/"none": a DNA without the board
   answers 404 or 501, and before launch nothing answers at all, and in both cases it is a
   fact that no verified trade exists. After launch, silence means "unavailable". */

const WITH_PRICE = ["reliable", "moderate", "low_liquidity", "low_confidence"];
export const CONFIDENCE_LABEL = {
  reliable: "Reliable", moderate: "Moderate", low_liquidity: "Low liquidity", low_confidence: "Low confidence",
};

function posInt(v) { return Number.isSafeInteger(v) && v > 0 ? v : null; }

/* market, fx: results of api.get() ({ state, data }). opts: { launched, now (ms) }. */
export function derivePrice(market, fx, opts = {}) {
  const launched = !!opts.launched;
  const now = (opts.now ?? Date.now()) / 1000;
  const base = { state: "unavailable", detail: null, satPerQbq: null, usdPerQbq: null, fx: null, status: null,
                 confidence: null, priceTime: null, ageSecs: null, verifiedTrades: null, bestBid: null, bestAsk: null,
                 usable: false, reason: null };
  if (!market || market.state === "loading") return { ...base, state: "loading" };
  if (market.state === "not_found" || market.state === "unsupported") {
    return { ...base, state: "forming", detail: "none", reason: "no_board" };
  }
  if (market.state !== "ok") {
    return launched ? { ...base, state: "unavailable", reason: "no_answer" }
                    : { ...base, state: "forming", detail: "none", reason: "prelaunch" };
  }
  const mk = market.data && typeof market.data.market === "object" && market.data.market ? market.data.market : market.data;
  if (!mk || typeof mk !== "object") return { ...base, state: "unavailable", reason: "format" };
  const status = typeof mk.market_status === "string" ? mk.market_status : null;
  const price = posInt(mk.reference_price);
  const priceTime = posInt(mk.price_time);
  const out = { ...base,
    status,
    confidence: Number.isSafeInteger(mk.confidence_score) && mk.confidence_score >= 0 && mk.confidence_score <= 100 ? mk.confidence_score : null,
    priceTime,
    ageSecs: priceTime ? Math.max(0, Math.round(now - priceTime)) : null,
    verifiedTrades: Number.isSafeInteger(mk.verified_trades) && mk.verified_trades >= 0 ? mk.verified_trades : null,
    bestBid: posInt(mk.best_bid), bestAsk: posInt(mk.best_ask),
  };
  if (price && (status === "stale" || WITH_PRICE.includes(status))) {
    out.state = status === "stale" ? "stale" : "sufficient";
    out.satPerQbq = price;
    const usd = fx && fx.state === "ok" && typeof fx.data.USD === "number" && fx.data.USD > 0 && Number.isFinite(fx.data.USD) ? fx.data.USD : null;
    out.fx = usd ? "ok" : "unavailable";
    out.btcUsd = usd;
    out.usdPerQbq = usd ? price / 1e8 * usd : null;
    // A value may be put on mined QBQ only when the price is current and at least moderately backed.
    out.usable = out.state === "sufficient" && (status === "reliable" || status === "moderate");
    return out;
  }
  if (out.bestBid || out.bestAsk) return { ...out, state: "bidask" };
  return { ...out, state: "forming", detail: out.verifiedTrades ? "insufficient" : "none" };
}
