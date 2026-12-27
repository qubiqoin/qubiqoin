// Mainnet v1 exposes an archive. A legacy record is never a new offer.
const MAX = 2_100_000_000_000_000;
const SCALE = 100_000_000;
const validInterval = n => Number.isSafeInteger(n) && n >= 600 && n <= 30 * 86400;
const STATES = ["open", "matched", "expired", "cancelled"];
export const idOK = id => typeof id === "string" && /^[0-9a-f]{64}$/.test(id);
export const link = id => "https://qubiqoin.com/exchange/#" + id;
export const now = () => Math.floor(Date.now() / 1000);
const units = (n, min) => Number.isSafeInteger(n) && n >= min && n <= MAX;
const amounts = row => units(row?.qbq_qubits, 100000) && units(row?.btc_sats, 2000);
const time = n => Number.isSafeInteger(n) && n >= 500000000 && n <= 4102444800;
export const decimal = n => Math.floor(n / SCALE) + "." + String(n % SCALE).padStart(8, "0");
export const fresh = (snapshot, at = now()) => !!snapshot && Math.abs(at - snapshot.time) <= 90;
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
  const deny = () => { throw new Error("Invalid cancellation archive"); };
  if (data?.version !== 1 || data.network !== "mainnet" || data.pair !== "QBQ/BTC" ||
      data.mode !== "cancel_only" || data.settlement !== false || data.price !== null || !time(data.time) ||
      !["orders","trades","requests","history"].every(key => Array.isArray(data[key]) && data[key].length === 0) ||
      !Array.isArray(data.activity) || !Array.isArray(data.legacy_requests) ||
      data.activity.length + data.legacy_requests.length > 1024) deny();
  const all = new Map();
  for (const rows of [data.legacy_requests, data.activity]) {
    for (const row of rows) {
      if (!validRow(row) || all.has(row.id) || row.created > data.time + 90 ||
          row.updated > data.time || row.maker_online_until !== null) deny();
      if (rows === data.legacy_requests) {
        if (!["open","matched"].includes(row.state) || row.expires <= data.time) deny();
      } else if (row.state !== "cancelled" && !(row.state === "expired" && row.expires <= data.time)) deny();
      all.set(row.id, row);
    }
  }
  return { ...data, all };
}

export function allowed(kind, row, owner, at = now()) {
  return kind === "cancel" && idOK(owner) && validRow(row) && time(at) &&
    row.maker_online_until === null && row.created <= at + 90 && row.expires > at &&
    ["open", "matched"].includes(row.state) && mine(row, owner);
}

export function action(kind, row) {
  if (kind !== "cancel" || !validRow(row) || row.maker_online_until !== null ||
      !["open", "matched"].includes(row.state) || row.expires <= now()) {
    throw new Error("Only existing open or matched requests can be cancelled.");
  }
  return {
    kind, id:row.id, side:row.side,
    qbq_qubits:row.qbq_qubits, btc_sats:row.btc_sats, created:now(), expires:row.expires,
    nonce:Array.from(crypto.getRandomValues(new Uint8Array(16)), n => n.toString(16).padStart(2, "0")).join(""),
  };
}
