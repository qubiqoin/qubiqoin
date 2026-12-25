// The Windows planner consumes marketSnapshot-validated requests. Nothing in
// this file authorizes a match, estimates settlement or changes signed terms.
export const MAX_UNITS = 2_100_000_000_000_000;
export const MAX_ROWS = 3000;
const SCALE = 100_000_000n;
const SOURCES = new Set(["bitstamp", "kraken", "gemini"]);
const now = () => Math.floor(Date.now() / 1000);
const positive = n => Number.isSafeInteger(n) && n > 0;
const units = (n, min = 0) => Number.isSafeInteger(n) && n >= min && n <= MAX_UNITS;

// Use the selected indicative rate once, with integer arithmetic. Round in
// the maker's favour and never reprice a draft on a background refresh.
export function atRequestRate(side, quantity, row) {
  if (!["buy", "sell"].includes(side) || !units(quantity, 1) || row?.side === side ||
      !["buy", "sell"].includes(row?.side) || !units(row.qbq_qubits, 1) || !units(row.btc_sats, 1)) return null;
  const d = BigInt(row.qbq_qubits);
  const value = (BigInt(quantity) * BigInt(row.btc_sats) + (side === "sell" ? d - 1n : 0n)) / d;
  return value > 0n && value <= BigInt(MAX_UNITS) ? Number(value) : null;
}

function quote(raw) {
  if (!raw || Array.isArray(raw) || raw.version !== 1 || raw.pair !== "BTC/USD" ||
      !positive(raw.cents) || !positive(raw.at) || !Array.isArray(raw.sources) ||
      raw.sources.length < 2 || raw.sources.length > 3) return false;
  const sources = new Set(raw.sources);
  return sources.size === raw.sources.length && [...sources].every(s => SOURCES.has(s));
}

// Check age again on each render. Formatters take this checked quote or null.
export function readFx(raw, nowSeconds = now()) {
  return quote(raw) && positive(nowSeconds) && raw.at <= nowSeconds && nowSeconds - raw.at < 120
    ? raw : null;
}

// All ratios are positive. Round half up once at the requested precision,
// including when the full numerator would be too large for a JS Number.
function fixed(n, d, precision, minimum, group) {
  const scale = 10n ** BigInt(precision);
  const value = (n * scale + d / 2n) / d;
  let whole = (value / scale).toString();
  if (group) whole = whole.replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  const part = (value % scale).toString().padStart(precision, "0")
    .replace(/0+$/, "").padEnd(minimum, "0");
  return part ? whole + "." + part : whole;
}

function dollars(n, d, precision) {
  const amount = fixed(n, d, precision, 2, true);
  if (n > 0n && amount === "0.00") return precision === 2 ? "<$0.01" : "<$0.00000001";
  return "$" + amount;
}

export function btc(sats) {
  // Open interest can exceed the supply cap. Only the displayed sum may
  // exceed MAX_UNITS, never a request, target or executable combination.
  return Number.isSafeInteger(sats) && sats >= 0 ? fixed(BigInt(sats), SCALE, 8, 0, false) : "—";
}

export function usd(sats, fx) {
  if (!units(sats) || !quote(fx)) return "—";
  return dollars(BigInt(sats) * BigInt(fx.cents), SCALE * 100n, 2);
}

export function unitUsd(row, fx, compact = false) {
  if (!units(row?.btc_sats, 1) || !units(row?.qbq_qubits, 1) || !quote(fx)) return "—";
  const n = BigInt(row.btc_sats) * BigInt(fx.cents);
  const d = BigInt(row.qbq_qubits) * 100n;
  return dollars(n, d, compact && n * 100n >= d ? 2 : 8);
}

export function unitSats(row, compact = false) {
  if (!units(row?.btc_sats, 1) || !units(row?.qbq_qubits, 1)) return "—";
  const n = BigInt(row.btc_sats) * SCALE, d = BigInt(row.qbq_qubits);
  return fixed(n, d, compact && n >= d ? 2 : 8, 0, true);
}

// USD is a spending cap on buys and a requested BTC equivalent on sells.
// Round down to a whole satoshi. A click on Max rounds the displayed dollar
// budget up at 8 places, so it never loses a satoshi to a formatting round trip.
export function usdLimit(text, fx) {
  if (!quote(fx) || typeof text !== "string") return null;
  const m = /^(0|[1-9][0-9]{0,15})(?:\.([0-9]{1,8}))?$/.exec(text.trim());
  if (!m) return null;
  const subunits = BigInt(m[1]) * SCALE + BigInt((m[2] || "").padEnd(8, "0"));
  const sats = subunits * 100n / BigInt(fx.cents);
  return sats > 0n && sats <= BigInt(MAX_UNITS) ? Number(sats) : null;
}

export function usdBudget(sats, fx) {
  if (!units(sats, 1) || !quote(fx)) return "";
  const subunits = (BigInt(sats) * BigInt(fx.cents) + 99n) / 100n;
  const result = fixed(subunits, SCALE, 8, 2, false);
  return usdLimit(result, fx) === sats ? result : "";
}

// Cost is independent of quantity. A range-minimum tree finds the rightmost
// affordable index <= end without scanning every possible third request.
function costLookup(costs) {
  let base = 1;
  while (base < costs.length) base *= 2;
  const minima = new Float64Array(2 * base).fill(Infinity);
  minima.set(costs, base);
  for (let i = base - 1; i; --i) minima[i] = Math.min(minima[2 * i], minima[2 * i + 1]);
  return (end, cap) => {
    if (costs[end] <= cap) return end;
    if (minima[1] > cap) return -1;
    for (let node = base + end; node > 1; node >>= 1) {
      if ((node & 1) && minima[node - 1] <= cap) {
        --node;
        while (node < base) {
          node = 2 * node + 1;
          if (minima[node] > cap) --node;
        }
        return node - base;
      }
    }
    return -1;
  };
}

function planner(eligible, paying) {
  // Order equal quantities so the rightmost affordable third leg always
  // has the best price. For an equal quantity, three cheaper options always
  // dominate a fourth if minimizing cost. When maximizing receipts the same
  // holds for three better rates only if the other cap cannot bind.
  const keepAlternatives = paying && eligible.some(r => r.p > MAX_UNITS / 3);
  const rows = eligible.slice().sort((a, b) =>
    a.q - b.q || (paying ? a.p - b.p : b.p - a.p) || b.rank - a.rank)
    .filter((r, i, all) => all[i + 3]?.q !== r.q || (keepAlternatives && all[i + 3].p !== r.p));
  // Three bounded terms sum to <= 6.3e15, exactly representable as Number.
  const q = Float64Array.from(rows, r => r.q);
  const p = Float64Array.from(rows, r => r.p);
  const lastFit = costLookup(p);

  return (limit, quantityOnly = false) => {
    let total = 0, other = 0, count = 0, first, second, third;
    function consider(amount, counter, i, j = -1, k = -1) {
      const legs = k >= 0 ? 3 : j >= 0 ? 2 : 1;
      if (amount < total) return;
      if (amount === total) {
        if (quantityOnly || (counter === other && legs >= count)) return;
        if (paying ? counter < other : counter > other) return;
      }
      total = amount;
      other = counter;
      count = legs;
      first = i;
      second = j;
      third = k;
    }

    // Enumerate each pair once. For a fixed first request the largest
    // possible third quantity can only increase as the second decreases.
    for (let i = q.length - 1; i >= 0; --i) {
      if (q[i] > limit) continue;
      if (3 * q[i] < total || (quantityOnly && total === limit)) break;
      consider(q[i], p[i], i);
      for (let j = i - 1, end = -1; j >= 0; --j) {
        const amount = q[i] + q[j];
        if (amount + q[j] < total) break;
        const counter = p[i] + p[j];
        if (amount > limit || counter > MAX_UNITS) continue;
        consider(amount, counter, i, j);
        while (end + 1 < j && amount + q[end + 1] <= limit) ++end;
        const candidate = Math.min(end, j - 1);
        if (candidate < 0 || amount + q[candidate] < total) continue;
        const k = lastFit(candidate, MAX_UNITS - counter);
        if (k >= 0) consider(amount + q[k], counter + p[k], i, j, k);
      }
    }
    const items = [first, second, third].slice(0, count).map(i => rows[i])
      .sort((a, b) => a.rank - b.rank).map(r => r.row);
    return { items, total, other };
  };
}

export function plan(rows, owner, side, unit, target, at = now()) {
  if (!["buy", "sell"].includes(side) || !["QBQ", "BTC"].includes(unit) ||
      (target !== null && !units(target, 1))) throw new Error("Check the amount and direction.");
  if (!Array.isArray(rows) || rows.length > MAX_ROWS || !positive(at)) throw new Error("Invalid request book.");
  const qty = unit === "QBQ" ? "qbq_qubits" : "btc_sats";
  const counter = unit === "QBQ" ? "btc_sats" : "qbq_qubits";
  const paying = (unit === "BTC") === (side === "buy");
  const ids = new Set(), eligible = [];
  let sum = 0n;
  for (const row of rows) {
    if (typeof row?.id !== "string" || !row.id || ids.has(row.id) ||
        typeof row.maker !== "string" || !row.maker || !["buy", "sell"].includes(row.side) ||
        !units(row.qbq_qubits, 100_000) || !units(row.btc_sats, 2_000) ||
        !positive(row.created) || !positive(row.expires)) throw new Error("Invalid market request.");
    ids.add(row.id);
    if (row.state !== "open" || row.expires <= at || row.expires <= row.created ||
        row.side === side || row.maker === owner || row.taker !== null) continue;
    sum += BigInt(row[qty]);
    eligible.push({ row, q: row[qty], p: row[counter] });
  }

  eligible.sort(({ row: a }, { row: b }) => {
    const diff = BigInt(a.btc_sats) * BigInt(b.qbq_qubits) - BigInt(b.btc_sats) * BigInt(a.qbq_qubits);
    return diff === 0n ? a.created - b.created : (diff < 0n ? -1 : 1) * (side === "buy" ? 1 : -1);
  });

  let closest = null;
  const preview = { items: [], total: 0, other: 0 };
  eligible.forEach((entry, rank) => {
    entry.rank = rank;
    const { q, p, row } = entry;
    if (target !== null && q > target && (!closest || q < closest[qty])) closest = row;
    if (target === null && preview.items.length < 3 &&
        preview.total + q <= MAX_UNITS && preview.other + p <= MAX_UNITS) {
      preview.items.push(row);
      preview.total += q;
      preview.other += p;
    }
  });

  const solve = planner(eligible, paying);
  const result = target === null ? preview : solve(target);
  const coversBook = target !== null &&
    (target === MAX_UNITS || eligible.every(r => r.q <= Math.floor(target / 3)));
  const maxAvailable = coversBook ? result.total : solve(MAX_UNITS, true).total;
  const available = sum <= BigInt(Number.MAX_SAFE_INTEGER) ? Number(sum) : null;
  return { ...result, closest, exact: target === result.total, available, maxAvailable };
}
