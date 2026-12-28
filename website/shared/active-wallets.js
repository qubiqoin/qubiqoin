// Accept only the current readLockedBook result. Never infer an identity,
// a trade or an account balance from an open quote. No history is stored.
export function activeWallets(book, at) {
  if (!book?.ready || !book.qbqReady || !book.btcReady || !Number.isSafeInteger(at) ||
      !(book.time <= at + 15 && at < book.invalidateAt)) return null;

  function rank(rows, asset) {
    // The order book already rejects duplicate outpoints. Group by the full
    // owner key before abbreviating, and sum only the asset the maker locked.
    const keys = new Map();
    let total = 0n;
    for (const quote of rows) {
      const amount = BigInt(quote[asset]);
      const key = quote.owner;
      const entry = keys.get(key) ?? { key, amount:0n, count:0 };
      entry.amount += amount;
      entry.count++;
      keys.set(key, entry);
      total += amount;
    }
    const ordered = [...keys.values()].sort((a,b) => {
      if (a.amount !== b.amount) return a.amount > b.amount ? -1 : 1;
      return a.key.localeCompare(b.key);
    });
    let rank = 0;
    const leaders = ordered.slice(0,5).map(({key,amount,count}, i) => {
      if (!i || amount !== ordered[i-1].amount) rank = i+1;
      return { rank, label:key.slice(0,7) + "…" + key.slice(-6), amount, count };
    });
    return { total, keys:keys.size, leaders };
  }
  return { buyers:rank(book.buy, "btc_sats"), sellers:rank(book.sell, "qbq_qubits") };
}
