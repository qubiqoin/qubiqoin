"""Exercise native desktop contracts on a new, private Full DNA devnet.

Uses the release binaries selected by QUBIQOIN_WALLET_TEST_BIN_DIR. The
wallet, local node and miner share a temporary directory, never a user
profile. The test uses only the desktop API and public test passwords.
"""

import tempfile

from e2e_devnet import confirm_backup, run_plan, wait_confirmed, wait_synced
from walletctl import ApiError, PASSWORD_A, PASSWORD_B, Wallet, port_open

API = 42767
COIN = 100_000_000


def run(w):
    w.wait("private devnet", lambda s: s["chain"]["stage"] == "ready", 90)
    assert w.state()["app"]["devnet"] and w.state()["chain"]["mode"] == "full"
    w.call("/api/dna/inbound", {"allow_inbound": False, "upnp": False})

    def create(name, password):
        created = w.call("/api/wallets/create", dict(name=name, password=password))
        assert confirm_backup(w, created["tokens"])["ok"]
        return created["id"]

    def switch(wallet):
        if w.state()["active"] != wallet:
            assert w.call("/api/wallets/use", {"id": wallet})["unlocked"]
        wait_synced(w)

    def op(action, **args):
        return w.call("/api/plans/" + action, {"wallet": w.state()["active"], "args": args})

    def refused(action, **args):
        try:
            op(action, **args)
        except ApiError as e:
            assert e.status == 400, e.status
            return
        raise AssertionError("Unexpectedly accepted " + action)

    def key(wallet):
        switch(wallet)
        return op("key")["key"]

    def mine(until):
        w.call("/api/mining/start", {"backend": "cpu", "max_cpu": 50, "threads": 2})
        try:
            until()
        finally:
            w.call("/api/mining/stop", {})
        wait_synced(w)

    def send(plan):
        assert plan["detail"]["contract"] and plan["needs_acknowledgement"]
        outcome, _, _ = run_plan(w, plan, acknowledged=True)
        assert outcome["result"] == "sent", outcome.get("message")
        mine(lambda: wait_confirmed(w, outcome["txid"], timeout=150))
        return outcome["txid"] + ":0"

    def saved(desc):
        return next(c for c in w.call("/api/plans")["contracts"] if c["descriptor"] == desc)

    def deposit(template, participants):
        switch(owner)
        preview = op("preview", template=template)
        desc = preview["descriptor"]
        assert preview["address"].startswith("dqbq1")
        refused("save", descriptor=desc, backed_up=False)
        for wallet in participants:
            switch(wallet)
            check = op("inspect", descriptor=desc)
            assert check["address"] == preview["address"]
            assert sum(m["own"] for m in check["members"]) == 1
            assert op("save", descriptor=desc, backed_up=True)["backup"]
        switch(owner)
        refused("fund", descriptor=desc, amount="0.00000001")
        plan = op("fund", descriptor=desc, amount="1")
        assert plan["detail"]["address"] == preview["address"]
        point = send(plan)
        for wallet in participants:
            switch(wallet)
            outputs = saved(desc)["outputs"]
            assert len(outputs) == 1 and outputs[0]["outpoint"] == point
            assert outputs[0]["value"] == COIN
        return dict(descriptor=desc, outpoint=point)

    def co_sign(first, last, coin, payout, wrong):
        switch(first)
        plan = op("spend", **coin, destination=payout)
        assert plan["partial"] and plan["detail"]["required"] == 2
        refused("share", id=plan["id"], acknowledged=False)
        signed = op("share", id=plan["id"], acknowledged=True)["psqt"]
        refused("share", id=plan["id"], acknowledged=True)
        switch(last)
        refused("spend", **coin, destination=wrong, psqt=signed)
        final = op("spend", **coin, destination=payout, psqt=signed)
        assert final["detail"]["previous"] == 1
        assert final["detail"]["address"] == plan["detail"]["address"]
        assert final["detail"]["amount"] + final["fee"] == COIN
        send(final)
        refused("spend", **coin, destination=payout, psqt=signed)
        assert not saved(coin["descriptor"])["outputs"]

    owner = create("Owner", PASSWORD_A)
    mine(lambda: w.wait("mature test payouts", lambda s:
                        s["wallet"]["balance"]["available"] > 4 * COIN, 180))
    peer = create("Peer", PASSWORD_B)
    judge = create("Arbiter", PASSWORD_A)
    people = [owner, peer, judge]
    print("Three wallets on private Full DNA with mature devnet payouts", flush=True)

    vault = deposit(dict(kind="vault", keys=[key(wid) for wid in people],
                         required=2, height=None), people)
    switch(peer)
    dest = w.state()["wallet"]["receive"]["current"]
    co_sign(owner, judge, vault, dest, saved(vault["descriptor"])["address"])
    print("PASS Q-Vault funded, two of three signatures, confirmed payout", flush=True)

    escrow = deposit(dict(kind="escrow", buyer=key(owner), seller=key(peer),
                          arbiter=key(judge)), people)
    refused("fund", descriptor=escrow["descriptor"], amount="1")
    co_sign(judge, owner, escrow, "refund", "release")
    print("PASS Q-Escrow arbiter and buyer refund, release substitution rejected", flush=True)

    heir = deposit(dict(kind="inheritance", owner=key(owner), heir=key(peer),
                        blocks=50), [owner, peer])
    refused("spend", **heir, destination="claim")
    switch(owner)
    plan = op("spend", **heir, destination="claim")
    assert plan["detail"]["required"] == 1
    send(plan)
    switch(peer)
    assert not saved(heir["descriptor"])["outputs"]
    print("PASS Q-Inheritance early heir claim refused, owner withdrawal confirmed", flush=True)


if __name__ == "__main__":
    if any(port_open(p) for p in (API - 1, API)):
        raise SystemExit("Free test ports 42766 and 42767 first")
    with tempfile.TemporaryDirectory(prefix="qbq-contracts-") as home:
        wallet = Wallet(home, network="devnet", dna_api=API, dna_p2p=API - 1)
        try:
            run(wallet)
        finally:
            wallet.quit()
