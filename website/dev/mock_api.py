"""Mock of the QUBIQOIN node REST API for local preview, tests and screenshots.

    python website/dev/mock_api.py                         scenario "running" on 127.0.0.1:8787
    python website/dev/mock_api.py --scenario fresh
    python website/dev/mock_api.py --scenario running --market stale

EVERYTHING THIS SERVER RETURNS IS A FIXTURE. No block, transaction, address, name, peer, price
or hashrate below exists anywhere. The data is generated from a fixed seed in the shapes the real
node answers with (docs/spec/api.md, checked field by field against a development network; see
docs/evidence/website-live-node.md), so that every state of the pages can be seen without a node:
integers that can exceed 2^53 (nonce, difficulty, work, share_difficulty) are decimal strings,
the network map of "running" has country counts as a node started with --geo-db sends them (node
entries keep null coordinates), "partial" is a node in public mode (--public-api: no peer is
listed), and one block of a side branch is served by its hash (/__fixture names it). One thing is
deliberately NOT what the reference node does: /v1/btc-price exists (the node has no such route). Every
response carries the header "X-QBQ-Fixture: 1", the software version reads "0.0.0-fixture",
and the chains call themselves devnet or testnet, never mainnet. Python standard library only.

Scenarios (choose with --scenario, or per request with ?scenario=NAME or the header X-QBQ-Scenario)
  running       a small devnet-like chain: 2,000 blocks, five payout addresses, transactions with
                public amounts, payouts, names, peers, a network map and health indicators
  fresh         a testnet-like chain at height 12: one miner (work is concentrated), no
                transactions, no payouts yet, Q-ID not open yet, no swap board
  stale         "running", but the tip is five hours old and the node says it is not synced
  partial       "running" on a node without the archive capability, in public mode: address, name-history,
                rich-list and distribution endpoints answer 501 not_available_in_this_mode, and /v1/peers
                has the counts and no entries
  prelaunch503  every endpoint answers 503 (a proxy is up, the node is not)
  prelaunch     is simulated by NOT running this server: the connection is refused

Market states (choose with --market, or per request with ?market=NAME or the header X-QBQ-Market);
the swap board routes are provisional, see website/shared/price-state.js
  sufficient    a reference price backed by verified trades (default for running and partial)
  low           a reference price with the label "low liquidity"
  insufficient  two verified trades: price forming
  none          the board exists, with no trades and no offers: price forming
  bidask        no reference price, but a best bid and a best ask
  stale         a reference price whose newest trade is two days old (default for stale)
  nofx          a reference price, and /v1/btc-price answers 503
  unavailable   /v1/swap/* answers 503
  noboard       /v1/swap/* answers 501, as the real node does: no swap board (default for fresh)

Other options: --port, --host, --delay-ms (answer slowly, to see loading states).
GET /__fixture lists a few identifiers of the chosen scenario (used by shots.py).
GET /__advance mines one more fixture block that takes every waiting transaction, and GET /__pool adds a
waiting transaction: the live pages (the explorer, the landing pages' DNA Map) can then be watched following
the tip without a node.
"""
import argparse
import hashlib
import json
import random
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

QUBIT = 100_000_000
FIXTURE_VERSION = "0.0.0-fixture"
AUTH_BYTES = 37_078          # one participant authorization (consensus spec, section 14)

NETWORKS = {
    "devnet": {"chain_id": "qubiqoin-devnet-1", "hrp": "dqbq", "maturity": 2, "interval": 4, "qid_open": 5,
               "commit_min": 2, "period": 60, "grace": 20},
    "testnet": {"chain_id": "qubiqoin-testnet-1", "hrp": "tqbq", "maturity": 20, "interval": 360, "qid_open": 20,
                "commit_min": 2, "period": 2000, "grace": 200},
}
SCENARIOS = ("running", "fresh", "stale", "partial", "prelaunch503")
MARKETS = ("sufficient", "low", "insufficient", "none", "bidask", "stale", "nofx", "unavailable", "noboard")
DEFAULT_MARKET = {"running": "sufficient", "partial": "sufficient", "stale": "stale", "fresh": "noboard", "prelaunch503": "unavailable"}


def H(*parts):
    return hashlib.sha3_256("|".join(str(p) for p in parts).encode()).hexdigest()


# ---- Bech32m (BIP-350), for fixture addresses in the real format of consensus spec section 7

CHARSET = "qpzry9x8gf2tvdw0s3jn54khce6mua7l"


def _polymod(values):
    gen = (0x3B6A57B2, 0x26508E6D, 0x1EA119FA, 0x3D4233DD, 0x2A1462B3)
    chk = 1
    for v in values:
        top = chk >> 25
        chk = ((chk & 0x1FFFFFF) << 5) ^ v
        for i in range(5):
            if (top >> i) & 1:
                chk ^= gen[i]
    return chk


def _expand(hrp):
    return [ord(c) >> 5 for c in hrp] + [0] + [ord(c) & 31 for c in hrp]


def address_of(commitment_hex, hrp):
    data, acc, bits = [0], 0, 0
    for b in bytes.fromhex(commitment_hex):
        acc = (acc << 8) | b
        bits += 8
        while bits >= 5:
            bits -= 5
            data.append((acc >> bits) & 31)
        acc &= (1 << bits) - 1
    if bits:
        data.append((acc << (5 - bits)) & 31)
    mod = _polymod(_expand(hrp) + data + [0] * 6) ^ 0x2BC830A3
    return hrp + "1" + "".join(CHARSET[d] for d in data + [(mod >> 5 * (5 - i)) & 31 for i in range(6)])


def decode_address(addr, hrp):
    """The commitment (hex) of a well-formed address of this network, or None."""
    if not isinstance(addr, str) or addr != addr.lower() or not addr.startswith(hrp + "1"):
        return None
    try:
        data = [CHARSET.index(c) for c in addr[len(hrp) + 1:]]
    except ValueError:
        return None
    if len(data) != 59 or _polymod(_expand(hrp) + data) != 0x2BC830A3 or data[0] != 0:
        return None
    acc, bits, out = 0, 0, bytearray()
    for d in data[1:-6]:
        acc = (acc << 5) | d
        bits += 5
        if bits >= 8:
            bits -= 8
            out.append((acc >> bits) & 255)
            acc &= (1 << bits) - 1
    return out.hex() if len(out) == 32 and acc == 0 else None


# ---- the fixture chain

class Chain:
    """A deterministic pretend chain. Internally consistent (the supply invariant holds), so the
    explorer's screens add up; not a consensus implementation."""

    def __init__(self, network, blocks, miners, seed, with_txs=True):
        self.net = NETWORKS[network]
        self.network = network
        self.rng = random.Random(seed)
        self.blocks = []
        self.txs = {}
        self.utxo = {}                 # (txid, index) -> output record
        self.accounts = {}             # commitment -> [unpaid, since]
        self.names = {}                # name -> record
        self.name_history = {}         # name -> [ops]
        self.addr_hist = {}            # commitment -> [history rows]
        self.addr_first = {}
        self.pool = 0
        self.issued = 0
        self.credit_log = []           # per block: list of credited commitments
        self.miners = [(H("fixture/miner", network, i), w) for i, w in enumerate(miners)]
        self.users = [H("fixture/user", network, i) for i in range(9)]
        self.mempool = []
        self._build(blocks, with_txs)

    def addr(self, commitment):
        return address_of(commitment, self.net["hrp"])

    # -- construction

    def _seen(self, c, h):
        self.addr_first.setdefault(c, h)

    def _tx(self, h, age, ins, outs, fee):
        """ins: list of utxo keys. outs: list of dicts (kind, value, commitment, ...)."""
        txid = H("fixture/tx", self.network, h, len(self.txs), [k for k in ins])
        size = 6 + sum(36 + 42 + AUTH_BYTES for _ in ins) + sum(41 if o["kind"] == "pay" else 3 + len(o.get("data", "")) // 2 if o["kind"] == "data"
                                                                  else 73 if o["kind"] == "name_commit" else 108 + len(o.get("name", "")) for o in outs)
        inputs = []
        for k in ins:
            spent = self.utxo.pop(k)
            spent["spent_by"] = txid
            inputs.append({"txid": k[0], "index": k[1], "value": spent["value"], "address": self.addr(spent["commitment"]),
                           "kind": spent["kind"], "reward": bool(spent.get("reward")), "branch": 0, "signers": 1})
            self._hist(spent["commitment"], txid, h, age, 0, spent["value"])
        outputs = []
        for i, o in enumerate(outs):
            rec = {"index": i, "kind": o["kind"], "value": o.get("value", 0), "commitment": o.get("commitment"), "spent_by": None,
                   "name": o.get("name"), "op": o.get("op"), "target": o.get("target"), "data": o.get("data"), "height": h, "txid": txid,
                   "salt": H("fixture/salt", o.get("name")) if o["kind"] == "name" and o.get("op") == "register" else None,
                   "commit_hash": H("fixture/commit", txid, i) if o["kind"] == "name_commit" else None}
            outputs.append(rec)
            if o["kind"] != "data":
                self.utxo[(txid, i)] = rec
                self._seen(o["commitment"], h)
                self._hist(o["commitment"], txid, h, age, o.get("value", 0), 0)
        tx = {"txid": txid, "wtxid": H("fixture/wtx", txid), "size": size, "fee": fee, "height": h, "inputs": inputs, "outputs": outputs}
        self.txs[txid] = tx
        return tx

    def _hist(self, c, txid, h, age, received, sent):
        rows = self.addr_hist.setdefault(c, [])
        if rows and rows[-1]["txid"] == txid:
            rows[-1]["received"] += received
            rows[-1]["sent"] += sent
        else:
            rows.append({"txid": txid, "height": h, "age": age, "received": received, "sent": sent})

    def _spendable(self, c, h, kind="pay"):
        return sorted((k for k, o in self.utxo.items() if o["commitment"] == c and o["kind"] == kind
                       and (not o.get("reward") or h >= o["height"] + self.net["maturity"])), key=lambda k: (self.utxo[k]["height"], k))

    def _pay(self, h, age, sender, outs, min_fee=0, extra_in=()):
        """Spend from `sender` to `outs`, with change. Returns the tx, or None if funds are short."""
        need = sum(o.get("value", 0) for o in outs)
        ins, have = list(extra_in), sum(self.utxo[k]["value"] for k in extra_in)
        for k in self._spendable(sender, h):
            if k in ins:
                continue
            if have >= need + max(min_fee, 120_000) + 1000 and ins:
                break
            ins.append(k)
            have += self.utxo[k]["value"]
            if len(ins) >= 3:
                break
        fee = max(min_fee, 6 + len(ins) * (36 + 42 + AUTH_BYTES) + 41 * (len(outs) + 1))    # 1 qubit per byte
        if not ins or have < need + fee:
            return None
        change = have - need - fee
        full = list(outs) + ([{"kind": "pay", "value": change, "commitment": sender}] if change > 0 else [])
        return self._tx(h, age, ins, full, fee)

    def _build(self, n, with_txs):
        net, rng = self.net, self.rng
        ages, t = [], 40
        for _ in range(n):                      # block spacing, newest first: around 60 s
            ages.append(t)
            t += max(6, min(300, int(rng.expovariate(1 / 60))))
        ages.reverse()
        diff = 1_180_000
        prev = H("fixture/genesis", self.network)
        self.genesis = prev
        special = self._plan(n) if with_txs else {}
        weights = [w for _, w in self.miners]
        for h in range(1, n + 1):
            age = ages[h - 1]
            diff = max(200_000, int(diff * (1 + rng.uniform(-0.012, 0.0125))))
            txs = []
            if with_txs:
                for action in special.get(h, []):
                    tx = action(h, age)
                    if tx:
                        txs.append(tx)
                if h > 30 and rng.random() < 0.16:
                    sender = rng.choice(self.miners[:3])[0]
                    tx = self._pay(h, age, sender, [{"kind": "pay", "value": rng.randint(2, 900) * QUBIT // 10, "commitment": rng.choice(self.users)}])
                    if tx:
                        txs.append(tx)
            fees = sum(x["fee"] for x in txs)
            subsidy = 5 * QUBIT
            self.issued += subsidy
            self.pool += subsidy + fees
            finder = rng.choices(self.miners, weights)[0][0]
            n_shares = max(1, min(255, int(rng.gauss(31, 5))))
            credited = [finder] + [rng.choices(self.miners, weights)[0][0] for _ in range(n_shares)]
            slice_ = self.pool // 256
            for c in credited:
                acct = self.accounts.setdefault(c, [0, h])
                acct[0] += slice_
                self.pool -= slice_
            self.credit_log.append(credited)
            payouts = []
            pay_txid = H("fixture/payout", prev, h)
            if h >= net["interval"]:
                due = sorted((c for c, a in self.accounts.items() if a[1] <= h - net["interval"]), key=lambda c: (self.accounts[c][1], c))[:64]
                for j, c in enumerate(due):
                    value = self.accounts.pop(c)[0]
                    rec = {"index": j, "kind": "pay", "value": value, "commitment": c, "spent_by": None, "reward": True, "height": h, "txid": pay_txid}
                    self.utxo[(pay_txid, j)] = rec
                    self._seen(c, h)
                    payouts.append(rec)
            header = {"version": 1, "height": h, "prev": prev, "mmr_root": H("fixture/mmr", h), "tx_root": H("fixture/txroot", h, len(txs)),
                      "witness_root": H("fixture/wroot", h, len(txs)), "share_root": H("fixture/shares", h, n_shares),
                      "filter_hash": H("fixture/filter", h), "payout_digest": H("fixture/payouts", h, len(payouts)), "miner": finder,
                      "difficulty": diff, "nonce": rng.getrandbits(64)}
            block_hash = H("fixture/block", self.network, h, prev)
            size = 300 + 4 + 300 * n_shares + 4 + sum(4 + x["size"] for x in txs)
            for x in txs:
                x["block"] = block_hash
            self.blocks.append({**header, "hash": block_hash, "age": age, "size": size, "shares": n_shares,
                                "share_miners": len(set(credited[1:])), "txs": txs, "payouts": payouts, "fees": fees,
                                "subsidy": subsidy, "pool_after": self.pool, "issued": self.issued})
            prev = block_hash
        # a block of an abandoned branch at height n - 3: served by its hash only, never on the main chain
        self.side = None
        if n > 4:
            base = self.blocks[n - 4]
            self.side = {**{k: v for k, v in base.items() if k not in ("txs", "payouts")}, "hash": H("fixture/side", self.network, n - 3),
                         "nonce": self.rng.getrandbits(64), "age": base["age"] + 5, "txs": [], "payouts": [], "shares": 0, "share_miners": 0,
                         "size": 308, "fees": None, "pool_after": None}
        if with_txs:
            tip = n
            for i in range(2):                  # two transactions waiting in the mempool
                sender = self.miners[i][0]
                keys = self._spendable(sender, tip)[:1]
                if keys:
                    value = self.utxo[keys[0]]["value"]
                    fee = 37_300 * (2 - i)
                    self.mempool.append({"txid": H("fixture/mempool", i), "wtxid": H("fixture/mempool/w", i), "size": 37_247, "fee": fee,
                                         "inputs": [{"txid": keys[0][0], "index": keys[0][1], "value": value, "address": self.addr(sender),
                                                     "kind": "pay", "reward": True, "branch": 0, "signers": 1}],
                                         "outputs": [{"index": 0, "kind": "pay", "value": value - fee, "commitment": self.users[i], "spent_by": None}]})

    def _plan(self, n):
        """Hand-placed transactions so that every kind of output appears near the tip."""
        m0, m1, m2 = (m[0] for m in self.miners[:3])
        period, plan = self.net["period"], {}

        def at(h, fn):
            plan.setdefault(h, []).append(fn)

        def data(payload):
            return lambda h, age: self._pay(h, age, m1, [{"kind": "data", "data": payload.hex()}, {"kind": "pay", "value": 3 * QUBIT, "commitment": self.users[0]}])

        at(n - 64, data(b"QUBIQOIN fixture: a DATA output with printable text"))
        at(n - 52, data(b"<script>alert('escaped, never executed')</script>"))
        at(n - 31, data(bytes([0, 1, 2, 250, 251, 252, 0xDE, 0xAD, 0xBE, 0xEF])))

        def register(name, owner, commit_h, target):
            holder = {}

            def commit(h, age):
                tx = self._pay(h, age, owner, [{"kind": "name_commit", "value": 100_000, "commitment": owner}])
                if tx:
                    holder["key"] = (tx["txid"], 0)
                return tx

            def reveal(h, age):
                if "key" not in holder:
                    return None
                fee = (50 if len(name) == 3 else 10 if len(name) == 4 else 1) * QUBIT
                tx = self._pay(h, age, owner, [{"kind": "name", "value": 100_000, "commitment": owner, "name": name, "op": "register", "target": target}],
                               min_fee=fee, extra_in=[holder["key"]])
                if tx:
                    self.names[name] = {"outpoint": (tx["txid"], 0), "registered": h, "updated": h, "expiry": h + period, "owner": owner, "target": target}
                    self.name_history.setdefault(name, []).append({"height": h, "txid": tx["txid"], "op": "register", "owner": owner, "target": target})
                return tx

            at(commit_h, commit)
            at(commit_h + self.net["commit_min"] + 1, reveal)

        def update(name, h_at, new_owner, new_target, paid_to=None, price=0):
            def fn(h, age):
                rec = self.names.get(name)
                if not rec:
                    return None
                outs = [{"kind": "name", "value": 100_000, "commitment": new_owner, "name": name, "op": "update", "target": new_target}]
                if paid_to:
                    outs.append({"kind": "pay", "value": price, "commitment": paid_to})
                tx = self._pay(h, age, new_owner, outs, extra_in=[rec["outpoint"]])
                if tx:
                    rec.update(outpoint=(tx["txid"], 0), owner=new_owner, target=new_target, updated=h)
                    self.name_history[name].append({"height": h, "txid": tx["txid"], "op": "update", "owner": new_owner, "target": new_target})
                    if paid_to:
                        self.sale = {"name": name, "height": h, "txid": tx["txid"], "price": price}
                return tx
            at(h_at, fn)

        register("alex", m0, n - 44, self.users[1])
        update("alex", n - 12, m1, self.users[2], paid_to=m0, price=12 * QUBIT)        # sold: m1 pays m0 in the same transaction
        register("fixture-demo", m2, n - period - 14, m2)                              # expired, inside its grace period
        register("fixture-old", m2, n - period - self.net["grace"] - 40, self.users[4])  # grace over: state "expired"
        register("devnet-name", m1, n - 25, self.users[3])
        return plan

    # -- moving the fixture forward, for the live pages (GET /__advance and /__pool)

    def add_pool_tx(self):
        """One more transaction waiting in the mempool, from the next miner that has a spendable output."""
        tip, i = self.height, len(self.txs) + len(self.mempool)
        taken = {(x["txid"], x["index"]) for m in self.mempool for x in m["inputs"]}
        for sender, _ in self.miners:
            keys = [k for k in self._spendable(sender, tip) if k not in taken][:1]
            if keys:
                value, fee = self.utxo[keys[0]]["value"], 37_300
                txid = H("fixture/mempool/more", self.network, i, keys[0])
                self.mempool.append({"txid": txid, "wtxid": H("fixture/mempool/more/w", txid), "size": 37_247, "fee": fee,
                                     "inputs": [{"txid": keys[0][0], "index": keys[0][1], "value": value, "address": self.addr(sender),
                                                 "kind": "pay", "reward": True, "branch": 0, "signers": 1}],
                                     "outputs": [{"index": 0, "kind": "pay", "value": value - fee, "commitment": self.users[i % len(self.users)], "spent_by": None}]})
                return txid
        return None

    def advance(self):
        """One more block on top, carrying every waiting transaction. The supply invariant holds: the fees
        leave the outputs and enter the pool, the subsidy enters issued and the pool."""
        tip, h = self.blocks[-1], self.height + 1
        age = max(0, tip["age"] - 15)
        txs = []
        for m in self.mempool:
            for i in m["inputs"]:
                spent = self.utxo.pop((i["txid"], i["index"]), None)
                if spent is not None:
                    spent["spent_by"] = m["txid"]
                    self._hist(spent["commitment"], m["txid"], h, age, 0, spent["value"])
            outs = []
            for o in m["outputs"]:
                rec = {"index": o["index"], "kind": "pay", "value": o["value"], "commitment": o["commitment"], "spent_by": None, "name": None, "op": None,
                       "target": None, "data": None, "height": h, "txid": m["txid"], "salt": None, "commit_hash": None}
                outs.append(rec)
                self.utxo[(m["txid"], o["index"])] = rec
                self._seen(o["commitment"], h)
                self._hist(o["commitment"], m["txid"], h, age, o["value"], 0)
            tx = {"txid": m["txid"], "wtxid": m["wtxid"], "size": m["size"], "fee": m["fee"], "height": h, "inputs": m["inputs"], "outputs": outs}
            self.txs[m["txid"]] = tx
            txs.append(tx)
        self.mempool = []
        fees = sum(x["fee"] for x in txs)
        self.issued += 5 * QUBIT
        self.pool += 5 * QUBIT + fees
        self.credit_log.append([tip["miner"]])
        block_hash = H("fixture/block", self.network, h, tip["hash"])
        for x in txs:
            x["block"] = block_hash
        header = {**{k: tip[k] for k in ("version", "miner", "difficulty")}, "height": h, "prev": tip["hash"], "mmr_root": H("fixture/mmr", h),
                  "tx_root": H("fixture/txroot", h, len(txs)), "witness_root": H("fixture/wroot", h, len(txs)), "share_root": H("fixture/shares", h, 0),
                  "filter_hash": H("fixture/filter", h), "payout_digest": H("fixture/payouts", h, 0), "nonce": self.rng.getrandbits(64)}
        self.blocks.append({**header, "hash": block_hash, "age": age, "size": 608 + sum(4 + x["size"] for x in txs), "shares": 0, "share_miners": 0,
                            "txs": txs, "payouts": [], "fees": fees, "subsidy": 5 * QUBIT, "pool_after": self.pool, "issued": self.issued})
        return h

    # -- read side

    @property
    def height(self):
        return len(self.blocks)

    def block(self, ident):
        if isinstance(ident, int):
            return self.blocks[ident - 1] if 1 <= ident <= self.height else None
        if self.side and self.side["hash"] == ident:
            return self.side
        return next((b for b in self.blocks if b["hash"] == ident), None)

    def balance(self, c, h):
        conf = imm = 0
        for o in self.utxo.values():
            if o["commitment"] != c:
                continue
            if o.get("reward") and h < o["height"] + self.net["maturity"]:
                imm += o["value"]
            else:
                conf += o["value"]
        return conf, imm


# ---- the API over a chain

class Api:
    def __init__(self, scenario):
        self.scenario = scenario
        if scenario == "fresh":
            self.chain = Chain("testnet", 12, [1], seed=11, with_txs=False)
        else:
            self.chain = Chain("devnet", 2000, [34, 27, 18, 13, 8], seed=7)
        self.archive = scenario != "partial"
        self.tip_age = 5 * 3600 if scenario == "stale" else 0

    def t(self, age):
        return int(time.time()) - self.tip_age - age

    # -- serializers

    def out_json(self, o, with_spent=True):
        """The output object of docs/spec/api.md; with_spent adds `spent` and `spent_by` as /v1/tx has them."""
        c = self.chain
        d = {"index": o["index"], "kind": o["kind"], "value": o["value"], "address": c.addr(o["commitment"]) if o.get("commitment") else None,
             "name": o.get("name"), "op": o.get("op"), "target": c.addr(o["target"]) if o.get("target") else None,
             "salt": o.get("salt"), "commit_hash": o.get("commit_hash"), "data": o.get("data")}
        if o["kind"] == "data":
            d["value"] = 0
        if with_spent:
            pending = next((p["txid"] for p in c.mempool for i in p["inputs"] if (i["txid"], i["index"]) == (o.get("txid"), o["index"])), None)
            spent = o.get("spent_by") is not None
            # a node without the spender index knows that an output is spent, not by what (docs/spec/api.md, section 2.1)
            d["spent"] = spent
            d["spent_by"] = (o["spent_by"] if self.archive else None) if spent else pending
        return d

    def tx_summary(self, x):
        return {"txid": x["txid"], "fee": x["fee"], "size": x["size"], "inputs": len(x["inputs"]), "outputs": len(x["outputs"])}

    def block_summary(self, b):
        return {"height": b["height"], "hash": b["hash"], "time": self.t(b["age"]), "difficulty": str(b["difficulty"]), "miner": self.chain.addr(b["miner"]),
                "txs": len(b["txs"]), "shares": b["shares"], "size": b["size"], "fees": b["fees"], "subsidy": b["subsidy"]}

    # -- endpoints

    def info(self):
        c, tip = self.chain, self.chain.blocks[-1]
        # at most 90 intervals, and never the one from the genesis block to block 1 (docs/spec/api.md, section 2.1)
        recent = c.blocks[-91:] if c.height > 91 else c.blocks
        spans = [recent[i]["age"] - recent[i + 1]["age"] for i in range(len(recent) - 1)]
        mtp = sorted(b["age"] for b in c.blocks[-11:])[len(c.blocks[-11:]) // 2]
        return {"network": c.network, "chain_id": c.net["chain_id"], "version": FIXTURE_VERSION,
                "capabilities": ["full", "archive"] if self.archive else ["full"], "mode": "archive" if self.archive else "full", "prune_keep": None,
                "spender_index": self.archive, "public_api": self.scenario == "partial", "height": c.height, "tip": tip["hash"],
                "genesis": c.genesis, "median_time": self.t(mtp), "difficulty": str(tip["difficulty"]), "hashrate": float(tip["difficulty"] // 60),
                "block_time_avg": round(sum(spans) / len(spans), 1) if spans else None, "block_time_window": len(spans),
                "peers": len(PEERS) if self.scenario != "fresh" else 2,
                "mempool": {"count": len(c.mempool), "bytes": sum(x["size"] for x in c.mempool)}, "pool": c.pool, "issued": c.issued,
                "subsidy": 5 * QUBIT, "qid_open_height": c.net["qid_open"], "synced": self.scenario != "stale",
                "best_peer_height": c.height + (290 if self.scenario == "stale" else 0)}

    def supply(self):
        c = self.chain
        unpaid = sum(a[0] for a in c.accounts.values())
        utxo = sum(o["value"] for o in c.utxo.values())
        imm = sum(o["value"] for o in c.utxo.values() if o.get("reward") and c.height < o["height"] + c.net["maturity"])
        assert c.issued == c.pool + unpaid + utxo, "fixture supply invariant"
        return {"height": c.height, "issued": c.issued, "pool": c.pool, "unpaid_credits": unpaid, "utxo_total": utxo, "immature_rewards": imm,
                "max_supply": 21_000_000 * QUBIT, "subsidy": 5 * QUBIT, "next_halving_height": 2_100_001}

    def block(self, ident):
        c = self.chain
        b = c.block(int(ident) if ident.isdigit() else ident)
        if not b:
            return None
        main = b is not c.side
        pay = [{"index": p["index"], "address": c.addr(p["commitment"]), "value": p["value"], "outpoint": f"{p['txid']}:{p['index']}"} for p in b["payouts"]]
        head = {k: b[k] for k in ("version", "height", "prev", "mmr_root", "tx_root", "witness_root", "share_root", "filter_hash", "payout_digest", "miner")}
        return {**head, "difficulty": str(b["difficulty"]), "nonce": str(b["nonce"]), "work": str(b["difficulty"] * b["height"]), "miner_address": c.addr(b["miner"]),
                "timestamp": self.t(b["age"]), "hash": b["hash"], "size": b["size"], "confirmations": c.height - b["height"] + 1 if main else 0,
                "in_main_chain": main, "shares": b["shares"], "share_miners": b["share_miners"], "txs": [self.tx_summary(x) for x in b["txs"]], "payouts": pay,
                "fees": b["fees"], "subsidy": b["subsidy"], "pool_after": b["pool_after"]}

    def tx(self, txid):
        c = self.chain
        x = c.txs.get(txid)
        if x:
            return {"txid": x["txid"], "wtxid": x["wtxid"], "size": x["size"], "fee": x["fee"], "status": "confirmed", "in_main_chain": True,
                    "height": x["height"], "block": x["block"], "time": self.t(c.blocks[x["height"] - 1]["age"]), "confirmations": c.height - x["height"] + 1,
                    "spender_index": self.archive, "inputs": x["inputs"], "outputs": [self.out_json(o) for o in x["outputs"]]}
        m = next((p for p in c.mempool if p["txid"] == txid), None)
        if m:
            return {"txid": m["txid"], "wtxid": m["wtxid"], "size": m["size"], "fee": m["fee"], "status": "mempool", "in_main_chain": False,
                    "height": None, "block": None, "time": None, "confirmations": 0, "spender_index": self.archive,
                    "inputs": m["inputs"], "outputs": [self.out_json(o) for o in m["outputs"]]}
        return None

    def address(self, addr):
        c = self.chain
        com = decode_address(addr, c.net["hrp"])
        if com is None:
            return None
        conf, imm = c.balance(com, c.height)
        acct = c.accounts.get(com)
        unconf = sum(o["value"] for p in c.mempool for o in p["outputs"] if o["commitment"] == com)
        return {"address": addr, "commitment": com, "balance": {"confirmed": conf, "immature": imm, "unconfirmed": unconf},
                "utxo_count": sum(1 for o in c.utxo.values() if o["commitment"] == com), "tx_count": len(c.addr_hist.get(com, [])),
                "first_seen_height": c.addr_first.get(com),
                "mining": {"unpaid": acct[0], "since": acct[1], "next_payout_height": acct[1] + c.net["interval"]} if acct else None,
                "names": sum(1 for r in c.names.values() if r["owner"] == com)}

    def miner(self, addr):
        c = self.chain
        com = decode_address(addr, c.net["hrp"])
        if com is None:
            return None
        acct = c.accounts.get(com, [0, None])
        window = c.credit_log[-720:]
        mine = sum(row.count(com) for row in window)
        total = sum(len(row) for row in window) or 1
        return {"address": addr, "unpaid": acct[0], "since": acct[1], "next_payout_height": acct[1] + c.net["interval"] if acct[1] else None,
                "recent_shares": mine, "recent_blocks": sum(1 for b in c.blocks[-720:] if b["miner"] == com), "estimated_share_ppm": mine * 1_000_000 // total,
                "window": 720}

    def name(self, name):
        c = self.chain
        fee = (50 if len(name) == 3 else 10 if len(name) == 4 else 1) * QUBIT
        empty = {"owner": None, "target": None, "outpoint": None, "registered": None, "updated_height": None, "expiry": None, "grace_end": None}
        if c.height < c.net["qid_open"]:
            return {"name": name, "state": "opening_soon", "registrable": False, **empty, "fee_to_register": fee}
        r = c.names.get(name)
        if not r:
            return {"name": name, "state": "available", "registrable": True, **empty, "fee_to_register": fee}
        grace_end = r["expiry"] + c.net["grace"]
        state = "active" if c.height <= r["expiry"] else "grace" if c.height <= grace_end else "expired"
        return {"name": name, "state": state, "registrable": state == "expired", "owner": c.addr(r["owner"]), "target": c.addr(r["target"]),
                "outpoint": f"{r['outpoint'][0]}:{r['outpoint'][1]}", "registered": r["registered"], "updated_height": r["updated"],
                "expiry": r["expiry"], "grace_end": grace_end, "fee_to_register": fee}

    def richlist(self):
        c = self.chain
        bal = {}
        for o in c.utxo.values():
            bal[o["commitment"]] = bal.get(o["commitment"], 0) + o["value"]
        rows = sorted(bal.items(), key=lambda kv: -kv[1])
        return [{"rank": i + 1, "address": c.addr(k), "balance": v, "share_ppm": v * 1_000_000 // c.issued} for i, (k, v) in enumerate(rows)]

    def distribution(self):
        c, s = self.chain, self.supply()
        bal = {}
        for o in c.utxo.values():
            bal[o["commitment"]] = bal.get(o["commitment"], 0) + o["value"]
        edges = [0] + [QUBIT // 100 * 10 ** i for i in range(9)]
        bands = []
        for i, lo in enumerate(edges):
            hi = edges[i + 1] - 1 if i + 1 < len(edges) else 21_000_000 * QUBIT
            members = [v for v in bal.values() if lo <= v <= hi]
            bands.append({"min": lo, "max": hi, "addresses": len(members), "total": sum(members)})
        return {"height": c.height, "bands": bands, "pool": s["pool"], "unpaid_credits": s["unpaid_credits"], "immature_rewards": s["immature_rewards"]}

    def stats(self, rng):
        c = self.chain
        count = {"1h": 60, "24h": 1440, "7d": 10080, "30d": 43200, "all": 10 ** 9}.get(rng, 1440)
        blocks = c.blocks[-count:]
        step = max(1, -(-len(blocks) // 240))
        points = []
        for i in range(0, len(blocks), step):
            group = blocks[i:i + step]
            last, n = group[-1], len(group)
            first_age = c.blocks[group[0]["height"] - 2]["age"] if group[0]["height"] > 1 else group[0]["age"] + 60
            credited = set()
            for b in group:
                credited.update(c.credit_log[b["height"] - 1])
            points.append({"height": last["height"], "time": self.t(last["age"]), "difficulty": str(sum(b["difficulty"] for b in group) // n),
                           "hashrate": float(sum(b["difficulty"] for b in group) // n // 60), "block_time": round((first_age - last["age"]) / n, 1),
                           "issued": last["issued"], "pool": last["pool_after"], "shares": sum(b["shares"] + 1 for b in group),
                           "miners": len(credited), "txs": sum(len(b["txs"]) for b in group), "fees": sum(b["fees"] for b in group)})
        return {"range": rng, "points": points}

    def health(self):
        c = self.chain
        window = c.credit_log[-720:]
        tally = {}
        for row in window:
            for com in row:
                tally[com] = tally.get(com, 0) + 1
        total = sum(tally.values()) or 1
        top = sorted(tally.values(), reverse=True)
        top1, top3 = top[0] * 1_000_000 // total, sum(top[:3]) * 1_000_000 // total
        now_d = c.blocks[-1]["difficulty"]
        then_d = c.blocks[-1441]["difficulty"] if c.height > 1441 else c.blocks[0]["difficulty"]
        thresholds = {"block_time_max": 120.0, "block_time_min": 30.0, "block_time_min_intervals": 20, "block_time_window_blocks": 90,
                      "concentration_min_blocks": 20, "concentration_window_blocks": 720, "hashrate_change_24h_degraded_ppm": -500_000,
                      "hashrate_window_blocks": 60, "peers_min": 1, "reorg_degraded_depth": 3, "reorg_warning_depth": 6,
                      "top1_share_degraded_ppm": 333_334, "top1_share_warning_ppm": 500_000, "top3_share_degraded_ppm": 750_000}
        nodes = NODES if self.scenario != "fresh" else NODES[:2]
        warning, degraded = [], []
        if c.height >= 20:
            if top1 >= thresholds["top1_share_warning_ppm"]:
                warning.append(f"one payout address was credited with {top1} ppm of the work of the last 720 blocks")
            elif top1 >= thresholds["top1_share_degraded_ppm"]:
                degraded.append(f"one payout address was credited with {top1} ppm of the work of the last 720 blocks")
            if top3 >= thresholds["top3_share_degraded_ppm"] and top1 < thresholds["top1_share_warning_ppm"]:
                degraded.append(f"three payout addresses were credited with {top3} ppm of the work of the last 720 blocks")
        status, reasons = ("warning", warning + degraded) if warning else ("degraded", degraded) if degraded else ("ok", [])
        versions = {}
        for n in nodes:
            versions[n["version"]] = versions.get(n["version"], 0) + 1
        info = self.info()
        return {"height": c.height, "hashrate": info["hashrate"], "hashrate_change_24h_ppm": (now_d - then_d) * 1_000_000 // then_d if c.height > 1500 else None,
                "block_time_avg": info["block_time_avg"], "block_time_window": info["block_time_window"], "peers": info["peers"], "reasons": reasons,
                "top1_share_ppm": top1, "top3_share_ppm": top3, "reorgs_24h": {"count": 0 if self.scenario == "fresh" else 1, "max_depth": 0 if self.scenario == "fresh" else 1},
                "nodes_observed": len(nodes), "versions": versions,
                "seeds": {"configured": 2, "state": "not_asked" if self.scenario == "fresh" else "answering", "resolutions": 0 if self.scenario == "fresh" else 2,
                          "answers": 0 if self.scenario == "fresh" else 14},
                "status": status, "thresholds": thresholds}

    def netmap(self):
        nodes = NODES if self.scenario != "fresh" else NODES[:2]
        now = int(time.time())
        hour = lambda t: t - t % 3600        # noqa: E731  the node rounds every time of the map to the hour
        geo = self.scenario != "fresh"
        counts = {}
        for n in nodes:
            if n["country"]:
                counts[n["country"]] = counts.get(n["country"], 0) + 1
        countries = sorted(({"country": k, "lat": CENTRES.get(k, (None, None))[0], "lon": CENTRES.get(k, (None, None))[1], "nodes": v}
                            for k, v in counts.items()), key=lambda r: (-r["nodes"], r["country"]))
        # geography is never per node: the entries keep country, lat and lon as null (docs/spec/api.md, section 8)
        return {"at": hour(now), "every_secs": 60, "network": self.chain.network,
                "observer": "FIXTURE DATA. One observer's view; it does not see the whole network.",
                "geography": "country" if geo else "none", "geography_attribution": "FIXTURE country counts, from no real table" if geo else None,
                "nodes": [{**{k: v for k, v in n.items() if k not in ("country", "lat", "lon")}, "country": None, "lat": None, "lon": None,
                           "last_seen": hour(now - n["last_seen"] - self.tip_age)} for n in nodes],
                "countries": countries if geo else [], "nodes_total": len(nodes)}

    def fixture(self):
        c = self.chain
        data_tx = next((x["txid"] for x in c.txs.values() if any(o["kind"] == "data" and "3c736372" in (o.get("data") or "") for o in x["outputs"])), None)
        name_tx = next((x["txid"] for x in c.txs.values() if any(o["kind"] == "name" for o in x["outputs"])), None)
        return {"fixture": True, "scenario": self.scenario, "network": c.network, "height": c.height, "tip": c.blocks[-1]["hash"],
                "block_with_txs": next((b["height"] for b in reversed(c.blocks) if b["txs"] and b["payouts"]), c.height),
                "tx_data": data_tx, "tx_name": name_tx, "tx_any": next(iter(c.txs), None),
                "address_miner": c.addr(c.miners[0][0]), "address_user": c.addr(c.users[0]),
                "names": sorted(c.names), "name_available": "nobody-has-this", "block_side": c.side["hash"] if c.side else None}


# Peers and observed nodes: fixtures. Ids are made-up keyed hashes; there are no addresses.
def _nodes():
    rng = random.Random(3)
    places = [("DE", 51, 10), ("DE", 51, 10), ("US", 38, -97), ("US", 41, -74), ("US", 37, -122), ("GE", 42, 45), ("GE", 42, 45), ("JP", 36, 138),
              ("BR", -10, -52), ("AU", -25, 134), ("ZA", -29, 24), ("IN", 21, 78), ("GB", 54, -2), ("FR", 46, 2), ("CA", 56, -106), ("SG", 1, 104),
              ("NL", 52, 5), ("FI", 62, 26), ("PL", 52, 19), (None, None, None), (None, None, None), ("KR", 36, 128), ("AR", -34, -64)]
    kinds = ["full"] * 13 + ["light"] * 6 + ["archive"] * 2 + ["relay"] * 2
    out = []
    for i, (country, lat, lon) in enumerate(places):
        state = "connected" if i % 7 not in (5, 6) else ("stale" if i % 7 == 5 else "offline")
        out.append({"id": H("fixture/node", i)[:32], "kind": kinds[i], "capabilities": ["full", "archive"] if kinds[i] == "archive" else [kinds[i] if kinds[i] in ("full", "light", "relay") else "full"],
                    "version": FIXTURE_VERSION if i % 9 else "0.0.0-fixture-old",
                    "country": country, "lat": lat, "lon": lon, "state": state,
                    "last_seen": rng.randint(5, 50) if state == "connected" else rng.randint(900, 5000) if state == "stale" else rng.randint(20000, 90000)})
    return out


NODES = _nodes()
# country centres in whole degrees, as the node's own table has them (the fixture's countries only)
CENTRES = {}
for _n in NODES:
    if _n["country"]:
        CENTRES.setdefault(_n["country"], (_n["lat"], _n["lon"]))
PEERS = [{"id": H("fixture/peer", i)[:8], "direction": "outbound" if i % 3 else "inbound", "height_lag": i % 4 // 3,
          "user_agent": "/qubiqoind:%s/" % FIXTURE_VERSION if i != 5 else "/fixture-agent:<b>markup is escaped</b>/",
          "capabilities": ["full", "archive"] if i % 4 == 0 else ["full"] if i % 4 != 3 else ["full", "pruned"],
          "connected_for": (600 + i * 4211) // 3600 * 3600, "latency_ms": None if i == 7 else 10 * (2 + (i * 37) % 23)} for i in range(8)]


def market(state, api):
    """The provisional swap-board answers for one market state. Returns (status, body)."""
    now = int(time.time())
    if state == "noboard":
        return 501, err("not_available_in_this_mode", "the swap board is not part of this node yet")
    if state == "unavailable":
        return 503, err("unavailable", "swap board unavailable (fixture)")
    base = {"market_status": "reliable", "reference_price": 2150, "confidence_score": 81, "price_time": now - 240, "freshness_secs": 240,
            "verified_trades": 37, "window_secs": 86400, "best_bid": 2110, "best_ask": 2190, "bids": 6, "asks": 9}
    recent = [{"time": now - 240 - i * 1900, "qbq": (40 + 13 * i) * QUBIT, "price": 2150 + (i * 37) % 90 - 40, "verified": i != 4} for i in range(9)]
    if state == "low":
        base.update(market_status="low_liquidity", confidence_score=24, verified_trades=5)
        recent = recent[:5]
    elif state == "insufficient":
        base.update(market_status="insufficient", reference_price=None, confidence_score=0, price_time=None, freshness_secs=None, verified_trades=2,
                    best_bid=None, best_ask=None, bids=0, asks=0)
        recent = recent[:2]
    elif state == "none":
        base.update(market_status="unavailable", reference_price=None, confidence_score=0, price_time=None, freshness_secs=None, verified_trades=0,
                    best_bid=None, best_ask=None, bids=0, asks=0)
        recent = []
    elif state == "bidask":
        base.update(market_status="insufficient", reference_price=None, confidence_score=0, price_time=None, freshness_secs=None, verified_trades=1)
        recent = recent[:1]
    elif state == "stale":
        base.update(market_status="stale", confidence_score=12, price_time=now - 2 * 86400 - 3600, freshness_secs=2 * 86400 + 3600, verified_trades=0,
                    best_bid=None, best_ask=None, bids=0, asks=0)
        recent = [dict(r, time=r["time"] - 2 * 86400) for r in recent[:4]]
    return 200, {"market": base, "recent": recent}


def offers(state):
    now = int(time.time())
    if state == "noboard":
        return 501, err("not_available_in_this_mode", "the swap board is not part of this node yet")
    if state == "unavailable":
        return 503, err("unavailable", "swap board unavailable (fixture)")
    if state in ("insufficient", "none", "stale"):
        return 200, {"items": [], "next": None}
    rows = [{"side": "sell" if i % 2 else "buy", "qbq": (25 + 40 * i) * QUBIT, "price": 2190 + 15 * (i // 2) if i % 2 else 2110 - 12 * (i // 2),
             "expires": now + 3600 * (2 + i)} for i in range(8)]
    return 200, {"items": rows[:2] if state == "bidask" else rows, "next": None}


def err(code, message):
    return {"error": {"code": code, "message": message}}


def page(items, query, key, default=50):
    """A page as the node gives it: the array under the name of what it holds, and `next` as a cursor string or null."""
    try:
        limit = max(1, min(200, int(query.get("limit", [default])[0])))
        start = int(query.get("cursor", ["0"])[0])
    except ValueError:
        limit, start = default, 0
    chunk = items[start:start + limit]
    return {key: chunk, "next": str(start + limit) if start + limit < len(items) else None}


APIS = {}


def api_for(scenario):
    if scenario not in APIS:
        APIS[scenario] = Api(scenario)
    return APIS[scenario]


def route(path, query, scenario, market_state):
    """(status, json) for a GET."""
    if scenario == "prelaunch503":
        return 503, err("unavailable", "the node is not running (fixture scenario prelaunch503)")
    api = api_for(scenario)
    c = api.chain
    p = [x for x in path.split("/") if x]
    if p == ["__fixture"]:
        return 200, api.fixture()
    if p == ["__advance"]:
        return 200, {"fixture": True, "height": c.advance()}
    if p == ["__pool"]:
        return 200, {"fixture": True, "txid": c.add_pool_tx(), "mempool": len(c.mempool)}
    if not p or p[0] != "v1":
        return 404, err("not_found", "unknown path")
    p = p[1:]
    archive_missing = (501, err("not_available_in_this_mode", "this node does not keep the archive indexes"))
    hexid = lambda s: len(s) == 64 and all(ch in "0123456789abcdef" for ch in s)   # noqa: E731

    if p == ["info"]:
        return 200, api.info()
    if p == ["supply"]:
        return 200, api.supply()
    if p == ["blocks"]:
        before = query.get("before", [None])[0]
        end = int(before) - 1 if before and before.isdigit() else c.height
        try:
            limit = max(1, min(200, int(query.get("limit", ["50"])[0])))
        except ValueError:
            limit = 50
        rows = [api.block_summary(b) for b in reversed(c.blocks[max(0, end - limit):end])]
        return 200, {"blocks": rows, "next": rows[-1]["height"] if rows and rows[-1]["height"] > 1 else None}
    if len(p) == 2 and p[0] in ("block", "header"):
        if not (p[1].isdigit() or hexid(p[1])):
            return 400, err("bad_request", "expected a height or a 64-character block hash")
        b = api.block(p[1])
        return (200, b) if b else (404, err("not_found", "no such block"))
    if p == ["headers"]:
        # raw 300-byte headers; in the fixture only the nonce (the last 8 bytes, little-endian) carries real content
        try:
            start = int(query.get("from", ["0"])[0])
            count = max(0, min(2000, int(query.get("count", ["2000"])[0])))
        except ValueError:
            return 400, err("bad_request", "from and count are numbers")
        chosen = c.blocks[max(0, start - 1):max(0, start - 1) + count] if start >= 1 else []
        rows = [("00" * 292) + b["nonce"].to_bytes(8, "little").hex() for b in chosen]
        return 200, {"from": start, "count": len(rows), "first_hash": chosen[0]["hash"] if chosen else None, "headers": rows}
    if len(p) == 3 and p[0] == "utxo":
        o = c.utxo.get((p[1], int(p[2]) if p[2].isdigit() else -1))
        if not o:
            return 404, err("not_found", "no such unspent output")
        return 200, {**api.out_json(o, with_spent=False), "txid": o["txid"], "height": o["height"], "confirmations": c.height - o["height"] + 1,
                     "reward": bool(o.get("reward")), "spendable_height": o["height"] + c.net["maturity"] if o.get("reward") else o["height"]}
    if len(p) == 2 and p[0] == "tx":
        if not hexid(p[1]):
            return 400, err("bad_request", "a transaction id is 64 hex digits")
        x = api.tx(p[1])
        return (200, x) if x else (404, err("not_found", "no such transaction"))
    if p == ["mempool"]:
        txs = sorted(c.mempool, key=lambda x: -x["fee"] / x["size"])
        return 200, {"count": len(txs), "bytes": sum(x["size"] for x in txs),
                     "txs": [{"txid": x["txid"], "fee": x["fee"], "size": x["size"], "fee_per_kb": x["fee"] * 1000 // x["size"], "added": int(time.time()) - 40 - 75 * i, "depth": 0}
                             for i, x in enumerate(txs)]}
    if p == ["fee"]:
        return 200, {"min_relay": 1000, "estimates": {"next": 1400, "six": 1100, "day": 1000}, "dust_threshold": 1000}
    if len(p) == 2 and p[0] == "validate":
        com = decode_address(p[1], c.net["hrp"])
        return 200, {"valid": com is not None, "network": c.network if com else None, "commitment": com}
    if len(p) >= 2 and p[0] == "address":
        if not api.archive:
            return archive_missing
        a = api.address(p[1])
        if a is None:
            return 400, err("bad_request", "address: not an address of this network")
        if len(p) == 2:
            return 200, a
        com = a["commitment"]
        if p[2] == "utxos":
            rows = [{**api.out_json(o, with_spent=False), "txid": o["txid"], "height": o["height"], "confirmations": c.height - o["height"] + 1,
                     "reward": bool(o.get("reward")), "spendable_height": o["height"] + c.net["maturity"] if o.get("reward") else o["height"]}
                    for o in sorted(c.utxo.values(), key=lambda o: -o["height"]) if o["commitment"] == com]
            return 200, page(rows, query, "utxos")
        if p[2] == "txs":
            # transactions and, as on the real node, the mining payouts of the address (kind "reward": not a transaction)
            at = lambda h: {"block": c.blocks[h - 1]["hash"], "time": api.t(c.blocks[h - 1]["age"])}     # noqa: E731
            rows = [{"height": r["height"], **at(r["height"]), "txid": r["txid"], "received": r["received"], "sent": r["sent"], "kind": "tx",
                     "confirmations": c.height - r["height"] + 1} for r in c.addr_hist.get(com, [])]
            rows += [{"height": b["height"], **at(b["height"]), "txid": p_["txid"], "received": p_["value"], "sent": 0, "kind": "reward",
                      "confirmations": c.height - b["height"] + 1} for b in c.blocks for p_ in b["payouts"] if p_["commitment"] == com]
            rows.sort(key=lambda r: -r["height"])
            return 200, page(rows, query, "txs")
    if p == ["richlist"]:
        return (200, page(api.richlist(), query, "entries")) if api.archive else archive_missing
    if p == ["distribution"]:
        return (200, api.distribution()) if api.archive else archive_missing
    if p == ["names", "market"]:
        if c.height < c.net["qid_open"] or not c.names:
            return 200, {"listings": []}
        now = int(time.time())
        return 200, {"listings": [{"id": H("fixture/listing", 0), "name": "devnet-name", "kind": "ask", "price": 120 * QUBIT, "expires": now + 86400, "psqt": "70737174ff" + "00" * 24, "verified": False},
                                  {"id": H("fixture/listing", 1), "name": "alex", "kind": "bid", "price": 55 * QUBIT, "expires": now + 7200, "psqt": "70737174ff" + "11" * 24, "verified": False}]}
    if p == ["names", "sales"]:
        if not api.archive:
            return archive_missing
        return 200, {"sales": [c.sale] if getattr(c, "sale", None) else [], "next": None}
    if p == ["names"]:
        if not api.archive:
            return archive_missing
        owner = decode_address(query.get("owner", [""])[0], c.net["hrp"])
        return 200, page([api.name(n) for n, r in sorted(c.names.items()) if (owner is None or r["owner"] == owner) and api.name(n)["state"] in ("active", "grace")], query, "names")
    if len(p) >= 2 and p[0] == "name":
        name = p[1]
        ok = 3 <= len(name) <= 32 and all(ch in "abcdefghijklmnopqrstuvwxyz0123456789-" for ch in name) and name[0] != "-" and name[-1] != "-" and "--" not in name
        if not ok:
            return 400, err("bad_request", "a name is 3 to 32 characters of a-z, 0-9 and single hyphens inside")
        if len(p) == 2:
            return 200, api.name(name)
        if p[2] == "history":
            if not api.archive:
                return archive_missing
            rows = [{"height": r["height"], "txid": r["txid"], "op": r["op"], "owner": c.addr(r["owner"]), "target": c.addr(r["target"])}
                    for r in reversed(c.name_history.get(name, []))]
            return 200, {"name": name, **page(rows, query, "history")}
    if len(p) == 2 and p[0] == "miner":
        m = api.miner(p[1])
        return (200, m) if m is not None else (400, err("bad_request", "address: not an address of this network"))
    if p == ["shares"]:
        last = c.credit_log[-60:]
        return 200, {"pending": 21 if scenario != "fresh" else 3, "accepted_since_start": 4318 if scenario != "fresh" else 40,
                     "share_difficulty": str(c.blocks[-1]["difficulty"] // 32), "share_window": 4,
                     "recent": [{"hash": H("fixture/share", i), "height": c.height + 1, "miner": c.addr(c.miners[i % len(c.miners)][0])} for i in range(6)],
                     "miners_last_blocks": len({m for row in last for m in row}), "window": 60}
    if p == ["peers"]:
        peers = PEERS if scenario != "fresh" else PEERS[:2]
        rows = [{k: v for k, v in {**x, "height": c.height - x["height_lag"]}.items() if k != "height_lag"} for x in peers]
        inbound = sum(1 for x in rows if x["direction"] == "inbound")
        # public mode (scenario "partial") keeps the counts and lists no peer
        return 200, {"count": len(rows), "inbound": inbound, "outbound": len(rows) - inbound, "peers": [] if scenario == "partial" else rows}
    if p == ["netmap"]:
        return 200, api.netmap()
    if p == ["stats"]:
        return 200, api.stats(query.get("range", ["24h"])[0])
    if p == ["health"]:
        return 200, api.health()
    if p == ["market"]:
        # Empty request relay feed (qubiqoin-market Book::index), independent of the fixture chain.
        return 200, {"version": 1, "network": "mainnet", "pair": "QBQ/BTC", "time": int(time.time()), "settlement": False,
                     "mode": "cancel_only", "legacy_requests": [], "history": [],
                     "price": None, "orders": [], "trades": [], "requests": [], "activity": []}
    if p == ["btc-price"]:
        if market_state in ("nofx", "unavailable", "noboard"):
            return 503, err("unavailable", "no BTC/USD rate (fixture)")
        return 200, {"USD": 97000.0, "time": int(time.time()) - 30}
    if p == ["swap", "market"]:
        return market(market_state, api)
    if p == ["swap", "offers"]:
        return offers(market_state)
    return 404, err("not_found", "unknown path")


class QuietServer(ThreadingHTTPServer):
    """A browser that closes a connection early is not an error worth a traceback."""
    daemon_threads = True

    def handle_error(self, request, client_address):
        if isinstance(sys.exc_info()[1], (ConnectionError, TimeoutError)):
            return
        super().handle_error(request, client_address)


class Handler(BaseHTTPRequestHandler):
    server_version = "qubiqoin-mock-api/fixture"
    protocol_version = "HTTP/1.1"

    def _send(self, status, body):
        data = json.dumps(body, separators=(",", ":")).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Headers", "accept, content-type, x-qbq-scenario, x-qbq-market")
        self.send_header("X-QBQ-Fixture", "1")
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(data)

    def do_OPTIONS(self):
        self._send(200, {})

    def do_GET(self):
        url = urlparse(self.path)
        query = parse_qs(url.query)
        scenario = query.get("scenario", [self.headers.get("X-QBQ-Scenario") or self.server.scenario])[0]
        if scenario not in SCENARIOS:
            return self._send(400, err("bad_scenario", "scenario is one of " + ", ".join(SCENARIOS)))
        market_state = query.get("market", [self.headers.get("X-QBQ-Market") or self.server.market or DEFAULT_MARKET[scenario]])[0]
        if market_state not in MARKETS:
            return self._send(400, err("bad_market", "market is one of " + ", ".join(MARKETS)))
        if self.server.delay:
            time.sleep(self.server.delay)
        try:
            status, body = route(url.path, query, scenario, market_state)
        except Exception as e:      # a fixture bug must look like a server error, not a hang
            status, body = 500, err("fixture_error", repr(e))
        self._send(status, body)

    do_HEAD = do_GET

    def do_POST(self):
        self._send(501, err("not_available_in_this_mode", "the mock API is read-only"))

    def log_message(self, fmt, *args):
        if self.server.verbose:
            sys.stderr.write("mock_api: " + fmt % args + "\n")


def main(argv=None):
    ap = argparse.ArgumentParser(description="Mock QUBIQOIN node API. FIXTURE DATA ONLY.")
    ap.add_argument("--host", default="127.0.0.1")
    ap.add_argument("--port", type=int, default=8787)
    ap.add_argument("--scenario", default="running", choices=SCENARIOS)
    ap.add_argument("--market", default=None, choices=MARKETS)
    ap.add_argument("--delay-ms", type=int, default=0)
    ap.add_argument("--verbose", action="store_true")
    args = ap.parse_args(argv)
    server = QuietServer((args.host, args.port), Handler)
    server.scenario, server.market, server.delay, server.verbose = args.scenario, args.market, args.delay_ms / 1000, args.verbose
    if args.scenario != "prelaunch503":
        api_for(args.scenario)          # build the fixture chain before the first request
    print(f"mock API (FIXTURE DATA) on http://{args.host}:{args.port}  scenario={args.scenario}  market={args.market or DEFAULT_MARKET[args.scenario]}", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
