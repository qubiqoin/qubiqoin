// The archive never contributes to a price, order book or trading action.
export function readArchive(data, now = Math.floor(Date.now()/1000)) {
  if (data?.version !== 1 || data.network !== "mainnet" || data.pair !== "QBQ/BTC" ||
      data.mode !== "cancel_only" || data.settlement !== false || data.price !== null ||
      !Number.isSafeInteger(data.time) || data.time > now + 15 || data.time <= now - 90 ||
      !["requests", "orders", "trades", "history"].every(key => Array.isArray(data[key]) && !data[key].length) ||
      !Array.isArray(data.activity) || !Array.isArray(data.legacy_requests) ||
      data.activity.length + data.legacy_requests.length > 1024) return null;
  const seen=new Set(), records=[];
  const id=value=>typeof value==="string" && /^[a-f0-9]{64}$/.test(value);
  const units=(n,min)=>Number.isSafeInteger(n)&&n>=min&&n<=2100000000000000;
  for (const rows of [data.legacy_requests, data.activity]) {
    for (const row of rows) {
      if(!id(row?.id) || seen.has(row.id) || !id(row.maker) ||
         (row.taker!==null && (!id(row.taker)||row.taker===row.maker)) ||
         !["buy","sell"].includes(row.side) || !["open","matched","expired","cancelled"].includes(row.state) ||
         !units(row.btc_sats,2000) || !units(row.qbq_qubits,100000) ||
         ![row.created,row.updated,row.expires].every(Number.isSafeInteger) ||
         row.created<500000000 || row.created>4102444800 || row.updated>data.time ||
         row.updated+90<row.created || row.updated>row.expires ||
         row.expires-row.created<600 || row.expires-row.created>30*86400) return null;
      if (row.maker_online_until !== null || row.expires > 4102444800 ||
          row.expires + 86400 <= data.time) return null;
      if (rows === data.legacy_requests) {
        if (!["open","matched"].includes(row.state) || row.expires <= data.time ||
            (row.state === "open") !== (row.taker === null)) return null;
      } else if (row.state !== "cancelled" && !(row.state === "expired" && row.expires <= data.time)) {
        return null;
      }
      seen.add(row.id);
      records.push(row);
    }
  }
  return records.sort((a,b) => b.updated - a.updated || a.id.localeCompare(b.id));
}
