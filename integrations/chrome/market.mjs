// The v1 Mainnet feed reports unfunded requests only. A conversion
// quote can estimate a request's value, never prove a QBQ trade.
const MAX = 2_100_000_000_000_000;
const SCALE = 100_000_000;
// The picker is deliberately narrower than the protocol. Older clients
// can still publish any valid interval between ten minutes and thirty days.
export const REQUEST_HOURS = Object.freeze([1, 6, 12, 24, 72, 168, 336, 720]);
const validInterval = n => Number.isSafeInteger(n) && n >= 600 && n <= 30 * 86400;
export function requestLifetime(hours) {
  const match = REQUEST_HOURS.find(h => h === hours || String(h) === hours);
  return match === undefined ? null : match * 3600;
}
const STATES = ["open", "matched", "expired", "cancelled"];
export const idOK = id => typeof id === "string" && /^[0-9a-f]{64}$/.test(id);
export const link = id => "https://qubiqoin.com/exchange/#" + id;
export const now = () => Math.floor(Date.now() / 1000);
const units = (n, min) => Number.isSafeInteger(n) && n >= min && n <= MAX;
const amounts = row => units(row?.qbq_qubits, 100000) && units(row?.btc_sats, 2000);
const time = n => Number.isSafeInteger(n) && n >= 500000000 && n <= 4102444800;
export const decimal = n => Math.floor(n / SCALE) + "." + String(n % SCALE).padStart(8, "0");
export const fresh = (snapshot, at = now()) => !!snapshot && Math.abs(at - snapshot.time) <= 90;
export const open = (row, at = now()) => row?.state === "open" && row.expires > at;
export const mine = (row, owner) => !!owner && (row.maker === owner || row.taker === owner);

export function lookupId(text) {
  const id = text.trim().replace(/^https:\/\/qubiqoin\.com\/ex?change\/#/, "").toLowerCase();
  return idOK(id) ? id : null;
}

export function parseUnits(text, min) {
  const match = /^(0|[1-9][0-9]{0,7})(?:\.([0-9]{1,8}))?$/.exec(text.trim());
  if (!match) return null;
  const value = Number(match[1]) * SCALE + Number((match[2] || "").padEnd(8, "0"));
  return units(value, min) ? value : null;
}

export function rate(row) {
  const n = row.btc_sats * SCALE / row.qbq_qubits;
  return n < 0.00000001 ? "<0.00000001" : n.toLocaleString("en-US", { maximumFractionDigits:8 });
}

export function sameRow(a, b) {
  return !!a && !!b && ["id", "maker", "taker", "side", "qbq_qubits", "btc_sats", "created", "expires", "state", "updated"]
    .every(key => a[key] === b[key]);
}

function validRow(row) {
  return amounts(row) && idOK(row.id) && idOK(row.maker) && ["buy", "sell"].includes(row.side) &&
    time(row.created) && time(row.expires) && validInterval(row.expires - row.created) && time(row.updated) &&
    STATES.includes(row.state) && (row.taker === null || (idOK(row.taker) && row.taker !== row.maker)) &&
    (row.state !== "open" || row.taker === null) && (row.state !== "matched" || idOK(row.taker));
}

export function marketSnapshot(data) {
  const deny = () => { throw new Error("Invalid market response"); };
  if (data?.version !== 1 || data.network !== "mainnet" || data.pair !== "QBQ/BTC" ||
      data.settlement !== false || data.price !== null || !time(data.time) ||
      !Array.isArray(data.orders) || data.orders.length !== 0 ||
      !Array.isArray(data.trades) || data.trades.length !== 0 ||
      !Array.isArray(data.activity) || data.activity.length > 1024 ||
      !Array.isArray(data.requests) || data.requests.length > data.activity.length) deny();

  // Book::index returns all retained activity and its exact active subset.
  // The budget and order book must see the same obligations, once per ID.
  const all = new Map();
  const active = new Set();
  for (const row of data.activity) {
    if (!validRow(row) || all.has(row.id) || row.created > data.time + 90 ||
        row.updated > data.time) deny();
    if (row.state === "open" || row.state === "matched") {
      if (row.expires <= data.time) deny();
      active.add(row.id);
    } else if (row.state === "expired" && row.expires > data.time) deny();
    all.set(row.id, row);
  }
  for (const row of data.requests) {
    if (!active.delete(row?.id) || !sameRow(all.get(row.id), row) ||
        all.get(row.id).maker_online_until !== row.maker_online_until) deny();
  }
  if (active.size) deny();
  return { ...data, all };
}

// User side is the opposite of the maker's side. Compare the exact integer
// ratios before rounding them for display.
export function book(rows, side, at = now()) {
  return rows.filter(r => open(r, at) && r.side !== side).sort((a, b) => {
    const diff = BigInt(a.btc_sats) * BigInt(b.qbq_qubits) - BigInt(b.btc_sats) * BigInt(a.qbq_qubits);
    return diff === 0n ? a.created - b.created : (diff < 0n ? -1 : 1) * (side === "buy" ? 1 : -1);
  });
}

export function allowed(kind, row, owner, at = now()) {
  if (!idOK(owner) || !amounts(row) || !["buy","sell"].includes(row.side) ||
      !time(at) || !time(row.expires) || row.expires <= at) return false;
  if (kind === "publish") return row.maker === owner && validInterval(row.expires - at);
  if (!validRow(row) || row.created > at + 90) return false;
  if (kind === "match") return open(row, at) && !mine(row, owner);
  return kind === "cancel" && ["open", "matched"].includes(row.state) && mine(row, owner);
}

export function action(kind, row) {
  return {
    kind, id:kind === "publish" ? "" : row.id, side:row.side,
    qbq_qubits:row.qbq_qubits, btc_sats:row.btc_sats, created:now(), expires:row.expires,
    nonce:Array.from(crypto.getRandomValues(new Uint8Array(16)), n => n.toString(16).padStart(2, "0")).join(""),
  };
}

// Native and Chrome share the same request planner. Select up to three whole
// requests without rounding or splitting a signed quantity. Prefer a single
// exact match, then the closest total within budget, then the best total price.
// A suggestion is never a reservation or a funded trade.
export function suggest(rows, owner, side, unit, target, at = now()) {
  if (!["buy","sell"].includes(side) || !["QBQ","BTC"].includes(unit) ||
      (target !== null && !units(target,1))) throw new Error("Check the amount and direction.");
  const eligible = book(rows, side, at).filter(r => !mine(r,owner));
  const qty = unit === "QBQ" ? "qbq_qubits" : "btc_sats";
  const counter = unit === "QBQ" ? "btc_sats" : "qbq_qubits";
  const paying = (unit === "BTC") === (side === "buy");
  let available = 0, closest = null;
  for (const r of eligible) {
    available += r[qty];
    if (target !== null && r[qty] > target && (!closest || r[qty] < closest[qty])) closest = r;
  }
  if (!Number.isSafeInteger(available)) available=null;
  function result(items) {
    const total=items.reduce((sum,r)=>sum+r[qty],0);
    const other=items.reduce((sum,r)=>sum+r[counter],0);
    return {items,closest,exact:target===total,total,other,available};
  }
  if (target === null) return result(eligible.slice(0,3));
  const single = eligible.find(r => r[qty]===target);
  if (single) return result([single]);

  // Stable amount sort preserves the best prices first for repeated sizes.
  // Two moving indices for each fixed first item keep this quadratic.
  const list=eligible.filter(r=>r[qty]<=target).sort((x,y)=>x[qty]-y[qty]);
  const size=list.length, first=new Array(size);
  for(let i=0;i<size;i++)first[i]=i&&list[i-1][qty]===list[i][qty]?first[i-1]:i;
  let chosen=[], best=0, price=0;
  function consider(total, other, a,b,c) {
    if (total < best) return;
    if (total === best) {
      if (other===price && chosen.length <= (c?3:b?2:1)) return;
      if (paying ? other<price : other>price) return;
    }
    best=total;price=other;
    chosen=c?[a,b,c]:b?[a,b]:[a];
  }
  for(let i=0;i<size;i++) {
    const a=list[i];
    consider(a[qty],a[counter],a);
    for(let j=i+1,k=size-1;j<size;j++) {
      const b=list[j],pair=a[qty]+b[qty];
      if(pair>target)break;
      const cost=a[counter]+b[counter];
      consider(pair,cost,a,b);
      while(k>j && pair+list[k][qty]>target)k--;
      if(k>j){
        const c=list[Math.max(first[k],j+1)];
        consider(pair+c[qty],cost+c[counter],a,b,c);
      }
    }
  }
  const selected=new Set(chosen);
  return result(eligible.filter(r=>selected.has(r)));
}
