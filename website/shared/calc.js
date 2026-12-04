/* QUBIQOIN mining calculator: the arithmetic, and nothing else.

   A pure ES module: no DOM, no network, no globals, no dependencies. The website's calculator
   (calc-ui.js) is a thin layer over it, and the desktop wallet can import this same file.
   Tests: node --test "website/tests/*.test.mjs"

   Sources of every constant: docs/spec/consensus-v1.md (sections 8.4, 8.6 and 10).

   What is exact and what is an estimate
     * Emission (subsidyAt, issuedAt, nextHalvingHeight) is exact integer arithmetic, in qubit.
     * A mining estimate is a statistical expectation. It is computed in floating point and
       rounded DOWN to whole qubit; it is not a ledger amount and not a promise.

   The model behind estimate()
     * Every miner is assumed to follow the reference software. Then rewards are proportional
       to hashrate (measured: docs/research/reward-economics.md). With the 4-block share window
       (decision 0002) the best timing strategy found is paid about 3 percent more than this
       model says, and the others less; that, and shares lost on a slow connection, are not modelled.
     * A share is a header that meets a target 32 times easier than the block target, so the
       network finds about 32 shares per block.
     * In the long run the reward pool pays out what flows into it (subsidy plus fees), so a
       miner with fraction s of the network's hashrate expects fraction s of that flow.
     * The number of shares one miner finds in a period is modelled as a Poisson variable.
       The range returned is the central interval of that distribution (90 % by default),
       each share valued at (subsidy + fees) / 32.
     * Not modelled: changes in difficulty, network hashrate or fees during the period, the
       state of the reward pool, stale shares, hardware faults, and the measured findings about
       the reward rules recorded in docs/known-reference-findings.md (R-1, R-2). */

export const QUBIT_PER_QBQ = 100_000_000;
export const INITIAL_SUBSIDY = 500_000_000;            // qubit: 5 QBQ
export const HALVING_INTERVAL = 2_100_000;             // blocks
export const TARGET_SPACING = 60;                      // seconds
export const SHARES_PER_BLOCK = 32;                    // share target = block target / 32
export const PAYOUT_ELIGIBILITY_BLOCKS = 360;          // mainnet payout interval
export const PAYOUT_MATURITY_BLOCKS = 100;             // mainnet reward maturity
export const PAYOUTS_PER_BLOCK = 64;
export const LAST_SUBSIDY_HEIGHT = 60_900_000;
export const TOTAL_ISSUANCE = 2_099_999_972_700_000n;  // qubit: 20,999,999.727 QBQ
export const MAX_SUPPLY = 2_100_000_000_000_000n;      // qubit: the nominal cap, 21,000,000 QBQ

const MAX_RATE = 1e30;                                 // H/s: beyond any real input, keeps arithmetic finite
const DAY = 86400;

/* A finite number >= 0, capped; anything else (NaN, a negative, a string that is not a number) is 0. */
function clean(v, cap = MAX_RATE) {
  const n = typeof v === "bigint" ? Number(v) : typeof v === "string" && v.trim() !== "" ? Number(v) : v;
  if (typeof n !== "number" || !(n > 0)) return 0;
  return n > cap ? cap : n;
}
function wholeQubit(x) {
  if (!(x > 0)) return 0;
  return x >= Number.MAX_SAFE_INTEGER ? Number.MAX_SAFE_INTEGER : Math.floor(x);
}

/* ------------------------------------------------------------------ emission (exact) */

/* The halving era of a block: 0 for heights 1..2,100,000. null for the genesis block and bad input. */
export function eraOf(height) {
  if (!Number.isSafeInteger(height) || height < 1) return null;
  return Math.floor((height - 1) / HALVING_INTERVAL);
}

/* Block subsidy in qubit: subsidy(0) = 0; 500,000,000 >> era; 0 from era 64 on. */
export function subsidyAt(height) {
  const era = eraOf(height);
  if (era === null || era >= 64) return 0;
  return Math.floor(INITIAL_SUBSIDY / Math.pow(2, era));
}

/* The first height that pays less than `height` does, or null when the subsidy is already 0. */
export function nextHalvingHeight(height) {
  const h = Number.isSafeInteger(height) && height >= 1 ? height : 1;
  if (subsidyAt(h) === 0) return null;
  return (eraOf(h) + 1) * HALVING_INTERVAL + 1;
}

/* Sum of the subsidies of blocks 1..height, in qubit, as a BigInt. */
export function issuedAt(height) {
  if (!Number.isSafeInteger(height) || height < 1) return 0n;
  let left = height, total = 0n;
  for (let era = 0; left > 0 && era < 64; era++) {
    const blocks = Math.min(left, HALVING_INTERVAL);
    const subsidy = Math.floor(INITIAL_SUBSIDY / Math.pow(2, era));
    if (subsidy === 0) break;
    total += BigInt(blocks) * BigInt(subsidy);
    left -= blocks;
  }
  return total;
}

/* ------------------------------------------------------------------ Poisson model of shares */

/* Inverse of the standard normal distribution (Acklam's rational approximation). */
function normalQuantile(p) {
  const a = [-3.969683028665376e+01, 2.209460984245205e+02, -2.759285104469687e+02, 1.383577518672690e+02, -3.066479806614716e+01, 2.506628277459239e+00];
  const b = [-5.447609879822406e+01, 1.615858368580409e+02, -1.556989798598866e+02, 6.680131188771972e+01, -1.328068155288572e+01];
  const c = [-7.784894002430293e-03, -3.223964580411365e-01, -2.400758277161838e+00, -2.549732539343734e+00, 4.374664141464968e+00, 2.938163982698783e+00];
  const d = [7.784695709041462e-03, 3.224671290700398e-01, 2.445134137142996e+00, 3.754408661907416e+00];
  if (p < 0.02425) {
    const q = Math.sqrt(-2 * Math.log(p));
    return (((((c[0] * q + c[1]) * q + c[2]) * q + c[3]) * q + c[4]) * q + c[5]) / ((((d[0] * q + d[1]) * q + d[2]) * q + d[3]) * q + 1);
  }
  if (p > 1 - 0.02425) return -normalQuantile(1 - p);
  const q = p - 0.5, r = q * q;
  return (((((a[0] * r + a[1]) * r + a[2]) * r + a[3]) * r + a[4]) * r + a[5]) * q / (((((b[0] * r + b[1]) * r + b[2]) * r + b[3]) * r + b[4]) * r + 1);
}

/* The smallest k with P(N <= k) >= p for N ~ Poisson(lambda). Exact for lambda <= 500, a
   normal approximation above that (where the two agree to well under one share in a thousand). */
export function poissonQuantile(lambda, p) {
  const l = clean(lambda, 1e18);
  if (l === 0) return 0;
  const prob = !(p > 0) ? 1e-9 : p >= 1 ? 1 - 1e-9 : p;
  if (l > 500) return Math.max(0, Math.round(l + normalQuantile(prob) * Math.sqrt(l)));
  let k = 0, term = Math.exp(-l), cdf = term;
  while (cdf < prob && k < 100000) { k += 1; term *= l / k; cdf += term; }
  return k;
}

/* The central interval of Poisson(lambda) that holds `coverage` of the probability. */
export function poissonInterval(lambda, coverage = 0.9) {
  const cov = coverage > 0 && coverage < 1 ? coverage : 0.9;
  const tail = (1 - cov) / 2;
  const low = poissonQuantile(lambda, tail), high = poissonQuantile(lambda, 1 - tail);
  return { low: Math.min(low, high), high: Math.max(low, high), coverage: cov };
}

/* ------------------------------------------------------------------ the estimate */

export const PERIODS = [["day", 1], ["week", 7], ["month", 30]];

/* Expected QBQ for a miner.

   input:
     hashrate          the miner's hashrate, H/s
     networkHashrate   the network's hashrate, H/s (live from /v1/info, or typed in)
     includesOwn       true when networkHashrate already contains this miner; by default the
                       miner's hashrate is ADDED to the network's
     height            the chain height, to pick the subsidy from the schedule (default 1)
     subsidy           qubit per block; overrides the schedule when given (live from /v1/info)
     feesPerBlock      qubit of fees per block, a recent average (default 0)
     coverage          probability mass of the range (default 0.9)

   result: { valid, reason, share, sharePpm, rewardPerBlock, sharesPerDay, periods: { day, week, month } }
   where each period is { days, expected, low, high, shares, sharesLow, sharesHigh, chanceOfNone },
   amounts in whole qubit. Nothing in the result is ever negative or NaN. */
export function estimate(input = {}) {
  const mine = clean(input.hashrate);
  const net = clean(input.networkHashrate);
  const height = Number.isSafeInteger(input.height) && input.height >= 1 ? input.height : 1;
  const subsidy = input.subsidy === undefined || input.subsidy === null ? subsidyAt(height) : clean(input.subsidy, Number(MAX_SUPPLY));
  const fees = clean(input.feesPerBlock, Number(MAX_SUPPLY));
  const rewardPerBlock = Math.floor(subsidy) + Math.floor(fees);
  const total = input.includesOwn ? Math.max(net, mine) : net + mine;
  const empty = { day: null, week: null, month: null };
  if (mine === 0) return { valid: false, reason: "no_hashrate", share: 0, sharePpm: 0, rewardPerBlock, sharesPerDay: 0, periods: empty };
  if (net === 0) return { valid: false, reason: "no_network_hashrate", share: 0, sharePpm: 0, rewardPerBlock, sharesPerDay: 0, periods: empty };
  const share = Math.min(1, mine / total);
  const blocksPerDay = DAY / TARGET_SPACING;
  const sharesPerDay = share * SHARES_PER_BLOCK * blocksPerDay;
  const perShare = rewardPerBlock / SHARES_PER_BLOCK;
  const periods = {};
  for (const [name, days] of PERIODS) {
    const lambda = sharesPerDay * days;
    const range = poissonInterval(lambda, input.coverage);
    periods[name] = {
      days,
      expected: wholeQubit(lambda * perShare),
      low: wholeQubit(range.low * perShare),
      high: wholeQubit(range.high * perShare),
      shares: lambda,
      sharesLow: range.low,
      sharesHigh: range.high,
      chanceOfNone: Math.exp(-lambda),
    };
  }
  return { valid: true, reason: null, share, sharePpm: Math.round(share * 1e6), rewardPerBlock, sharesPerDay, periods,
           coverage: poissonInterval(1, input.coverage).coverage };
}

/* ------------------------------------------------------------------ electricity */

/* powerW: watts at the wall. pricePerKwh: in any currency; the cost comes back in the same one. */
export function electricity(input = {}) {
  const watts = clean(input.powerW, 1e12);
  const price = clean(input.pricePerKwh, 1e9);
  const kwhPerDay = watts * 24 / 1000;
  const perDay = kwhPerDay * price;
  return { kwhPerDay, costPerDay: perDay, costPerWeek: perDay * 7, costPerMonth: perDay * 30 };
}

/* ------------------------------------------------------------------ payout stages */

/* The three stages between a share and spendable QBQ. Durations assume `blockTime` seconds
   per block (the 60-second target by default); real blocks arrive irregularly. Eligibility
   and maturity are rules about block counts, not a payment schedule. */
export function payoutStages(input = {}) {
  const bt = clean(input.blockTime, 86400) || TARGET_SPACING;
  return [
    { id: "eligibility", blocks: PAYOUT_ELIGIBILITY_BLOCKS, seconds: PAYOUT_ELIGIBILITY_BLOCKS * bt },
    { id: "queue", blocks: null, seconds: null, perBlock: PAYOUTS_PER_BLOCK },
    { id: "maturity", blocks: PAYOUT_MATURITY_BLOCKS, seconds: PAYOUT_MATURITY_BLOCKS * bt },
  ];
}

/* ------------------------------------------------------------------ value */

/* What an amount of qubit is worth at a reference price. satPerQbq is an integer number of
   satoshi per 1 QBQ. The BTC side is exact integer arithmetic (BigInt, truncated); the fiat
   side is an approximation and is null without a BTC/USD rate. */
export function valueOf(qubit, input = {}) {
  let q, price;
  try { q = BigInt(Number.isSafeInteger(qubit) || typeof qubit === "bigint" ? qubit : 0); } catch (e) { q = 0n; }
  try { price = BigInt(Number.isSafeInteger(input.satPerQbq) || typeof input.satPerQbq === "bigint" ? input.satPerQbq : 0); } catch (e) { price = 0n; }
  if (q <= 0n || price <= 0n) return { sat: null, usd: null };
  const sat = q * price / BigInt(QUBIT_PER_QBQ);
  const rate = clean(input.btcUsd, 1e12);
  return { sat, usd: rate > 0 ? Number(sat) / 1e8 * rate : null };
}

/* A hashrate typed as a number and a unit ("H/s", "kH/s", "MH/s", "GH/s", "TH/s") in H/s. */
export const HASH_UNITS = { "H/s": 1, "kH/s": 1e3, "MH/s": 1e6, "GH/s": 1e9, "TH/s": 1e12 };
export function toHashrate(value, unit) {
  const text = typeof value === "string" ? value.replace(/[\s,]/g, "") : value;
  return clean(text) * (HASH_UNITS[unit] || 1);
}
