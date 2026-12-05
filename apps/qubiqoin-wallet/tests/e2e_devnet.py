"""End-to-end run of the QUBIQOIN desktop wallet on a private Devnet.

The real release binaries (qubiqoin-wallet, qubiqoind, qubiqoin-miner) on
loopback, driven only through the wallet's own local API, the way its page
drives it. Ports 42700-42711 by default (see walletctl.PORT_BASE); data under
.local/devnet/wallet-app/e2e.

    python apps/qubiqoin-wallet/tests/e2e_devnet.py

What it does, in order: start the wallet headless, create a wallet, confirm
its backup, start the DNA (Full, the default), start mining with the real
miner on the CPU with 2 threads, wait for a payout to mature, create a second
wallet, send to it, see it confirmed, interrupt a signing run and continue it,
register a Q-ID name, point it at the second wallet, send to the name, renew
it, transfer it, switch to Light DNA and back with balances unchanged, stop
mining, lock, quit, and check that every child process is gone.

Timings are written to docs/evidence/wallet/e2e-result.json. No password and
no recovery phrase is printed or written anywhere by this script: the phrase
words the wallet returns are kept in memory for the backup confirmation and
dropped.
"""

import json
import os
import shutil
import sys
import time

sys.path.insert(0, os.path.dirname(__file__))
from walletctl import (API_A, API_B, P2P_A, P2P_B, PASSWORD_A, PASSWORD_B, ROOT, WORK, ApiError, Node,  # noqa: E402
                       Wallet, binaries, log, pid_alive, port_open)

DATA = os.path.join(WORK, "e2e")
NODE2 = os.path.join(WORK, "e2e-node2")
RESULT = os.path.join(ROOT, "docs", "evidence", "wallet", "e2e-result.json")
QBQ = 100_000_000

checks = []
timings = {}
observed = {}   # facts of the chain as the running programs reported them; nothing here is typed in
T0 = time.time()


def check(name, ok, detail=""):
    checks.append({"check": name, "ok": bool(ok), "detail": str(detail)})
    log(("[PASS] " if ok else "[FAIL] ") + name + (": " + str(detail) if detail else ""))
    if not ok:
        raise AssertionError(name + " " + str(detail))


def timed(key, seconds):
    timings[key] = round(seconds, 2)


def confirm_backup(w, tokens):
    quiz = w.call("/api/wallets/backup-quiz", {})
    answers = [{"position": p, "token": tokens[p - 1]} for p in quiz["positions"]]
    return w.call("/api/wallets/confirm-backup", {"answers": answers})


def run_plan(w, plan, acknowledged=False, cancel_after=None):
    """Signs and sends a reviewed plan; returns (outcome, seconds, progress seen)."""
    start = time.time()
    w.call("/api/send/execute", {"id": plan["id"], "acknowledged": acknowledged})
    seen = []
    cancelled = False
    while True:
        s = w.state()["signing"]
        mark = (s["phase"], s["done"], s["total"])
        if not seen or seen[-1] != mark:
            seen.append(mark)
        if cancel_after is not None and not cancelled and s["active"] and s["done"] >= cancel_after:
            w.call("/api/send/cancel", {})
            cancelled = True
        if not s["active"] and s["outcome"]:
            return s["outcome"], time.time() - start, seen
        if time.time() - start > 600:
            raise TimeoutError("signing did not end")
        time.sleep(0.1)


def wait_confirmed(w, txid, timeout=900):
    def confirmed(s):
        row = next((r for r in s["wallet"]["history"] if r["id"] == txid), None)
        return row is not None and row["state"] == "confirmed"
    return w.wait("confirmation of " + txid[:12], confirmed, timeout)


def wait_synced(w, timeout=300):
    """The wallet has scanned up to the height its node verifies."""
    def synced(s):
        return (s["chain"]["stage"] == "ready" and s["wallet"] is not None and s["chain"]["height"] is not None
                and s["wallet"]["height"] == s["chain"]["height"])
    return w.wait("the wallet to be in step with its node", synced, timeout)


def main():
    for d in (DATA, NODE2):
        shutil.rmtree(d, ignore_errors=True)
    for port in (P2P_A, API_A, P2P_B, API_B):
        check(f"port {port} is free", not port_open(port))
    node2 = Node(NODE2, api=API_B, p2p=P2P_B, peers=[f"127.0.0.1:{P2P_A}"])
    w = None
    try:
        start = time.time()
        w = Wallet(DATA, dna_api=API_A, dna_p2p=P2P_A)
        s, _ = w.wait("the DNA to be ready", lambda s: s["chain"]["stage"] == "ready", 90)
        timed("wallet_start_to_dna_ready_s", time.time() - start)
        check("Devnet is labelled as Devnet", s["app"]["devnet"] and s["app"]["network"] == "devnet")
        check("Full DNA is the default", s["chain"]["mode"] == "full" and s["chain"]["dna"]["phase"] == "running")
        check("the wallet started its own DNA as a child process", pid_alive(s["chain"]["dna"]["pid"]), s["chain"]["dna"]["pid"])
        check("the DNA is a full node on loopback", s["chain"]["dna"]["store_mode"] == "full" and s["chain"]["dna"]["listen_port"] == P2P_A)
        check("mining did not start with the wallet", s["miner"]["phase"] == "stopped")
        check("updates are honestly unavailable in this build", s["update"]["screen"]["title"] == "Updates are not available in this build")
        check("no wallet exists yet", s["wallets"] == [] and s["wallet"] is None)

        # ---- create wallet A and confirm its backup
        t = time.time()
        created = w.call("/api/wallets/create", {"name": "Main wallet", "password": PASSWORD_A})
        timed("create_wallet_s", time.time() - t)
        id_a = created["id"]
        check("the new wallet shows 24 words once", len(created["tokens"]) == 24 and not created["fixture"])
        check("every word carries its two digits", all(len(x) > 3 and x[-3] == "-" and x[-2:].isdigit() for x in created["tokens"]))
        s = w.state()
        check("a new wallet is unlocked, empty and not backed up", s["unlocked"] and s["wallet"]["balance"]["total"] == 0 and not s["wallet"]["backup_confirmed"])
        check("the backup is confirmed by typing four words back", confirm_backup(w, created["tokens"])["ok"])
        # Kept in memory only, to prove at the end that no word of it reached a log.
        words = set(created["tokens"])
        del created
        s = w.state()
        check("the backup is now confirmed", s["wallet"]["backup_confirmed"])
        check("a receiving address is ready", (s["wallet"]["receive"]["current"] or "").startswith("dqbq1"))
        check("mining did not start with the wallet being unlocked", s["miner"]["phase"] == "stopped")
        mining_address = s["wallet"]["mining"]["address"]
        # The rule the Mining tab states is the consensus constant of the source that was built.
        import re
        with open(os.path.join(ROOT, "crates", "qubiqoin-core", "src", "params.rs"), "r", encoding="utf-8") as f:
            constant = int(re.search(r"pub const SHARE_WINDOW: u64 = (\d+);", f.read()).group(1))
        observed["share_window_blocks"] = s["wallet"]["mining"]["share_window"]
        observed["genesis_reported_by_the_second_node"] = node2.info().get("genesis")
        check("the share window the wallet states is the consensus constant", observed["share_window_blocks"] == constant, f"{constant} blocks")

        # ---- the first-run answer: inbound allowed, the router not asked; a peer added by hand
        check("UPnP is off until the user allows it", s["settings"]["upnp"] is False and s["settings"]["first_run_done"] is False)
        w.call("/api/dna/inbound", {"allow_inbound": True, "upnp": False})
        w.call("/api/dna/peer", {"peer": f"127.0.0.1:{P2P_B}"})
        s, dt = w.wait("the DNA to connect to the second node", lambda s: s["chain"]["stage"] == "ready" and (s["chain"]["dna"]["outbound"] or 0) + (s["chain"]["dna"]["inbound"] or 0) >= 1, 120)
        timed("dna_restart_and_peer_connected_s", dt)
        check("the DNA is connected to a peer added by hand", True, s["chain"]["connection"]["text"])
        details = w.call("/api/dna/details")
        check("the peer list carries no address", details["available"] and len(details["peers"]) >= 1 and all(set(p) == {"direction", "height", "user_agent", "capabilities", "connected_for"} for p in details["peers"]), details["peers"])
        check("health comes from /v1/health", details["health"] is not None and details["health"]["status"] in ("ok", "degraded", "warning"), details["health"]["status"])
        check("the DNA Map has an honest answer", details["netmap"] is not None and "observer" in details["netmap"], str(details["netmap"]["nodes_total"]) + " observed")

        # ---- mining: one request starts it, the real miner on the CPU with 2 threads
        devices = w.call("/api/mining/devices")
        check("devices come from the miner's own list", devices["cpu_threads"] >= 1, f"{devices['cpu_threads']} threads, {len(devices['gpus'])} GPU entries, suggested {devices['suggested']['backend']}")
        t = time.time()
        w.call("/api/mining/start", {"backend": "cpu", "max_cpu": 50, "threads": 2})
        s, dt = w.wait("the first accepted share", lambda s: s["miner"]["accepted_shares"] > 0, 300, every=0.2)
        timed("start_mining_to_first_accepted_share_s", time.time() - t)
        check("the miner is the real one, on the CPU with 2 threads", s["miner"]["devices"] == ["CPU, 2 threads"] and pid_alive(s["miner"]["pid"]), s["miner"]["devices"])
        check("the miner was given the mining address", s["miner"]["address"] == mining_address)
        with open(os.path.join(DATA, "devnet", "miner-address.txt"), "r", encoding="utf-8") as f:
            check("the miner's file holds the address and nothing else", f.read().strip() == mining_address)
        s, dt = w.wait("the first payout", lambda s: any(r["kind"] == "mined" for r in s["wallet"]["history"]), 900)
        timed("start_mining_to_first_payout_s", time.time() - t)
        s, dt = w.wait("a payout to mature", lambda s: s["wallet"]["balance"]["available"] > 0, 900)
        timed("start_mining_to_first_spendable_payout_s", time.time() - t)
        check("a mature payout is spendable", s["wallet"]["mining"]["spendable"] > 0, f"{s['wallet']['balance']['available']} qubit at height {s['chain']['height']}")

        # ---- a second wallet (the first is locked meanwhile; the miner goes on)
        s, _ = w.wait("enough coins for the payments", lambda s: s["wallet"]["balance"]["available"] >= 8 * QBQ and len(s["wallet"]["coins"]) >= 8, 1800)
        created = w.call("/api/wallets/create", {"name": "Second wallet", "password": PASSWORD_B})
        id_b = created["id"]
        check("the second wallet's backup is confirmed", confirm_backup(w, created["tokens"])["ok"])
        words |= set(created["tokens"])
        del created
        s = w.state()
        addr_b = s["wallet"]["receive"]["current"]
        check("two wallet files, the new one active", len(s["wallets"]) == 2 and s["active"] == id_b and addr_b.startswith("dqbq1"))
        check("mining goes on while the first wallet is locked", s["miner"]["phase"] in ("mining", "waiting_for_work", "checking_node") and s["miner"]["address"] == mining_address, s["miner"]["phase"])
        try:
            w.call("/api/unlock", {"id": id_a, "password": PASSWORD_B})
            check("a wrong password is refused", False)
        except ApiError as e:
            check("a wrong password is refused", e.status == 400, e.message)
        w.call("/api/unlock", {"id": id_a, "password": PASSWORD_A})
        s, _ = wait_synced(w)
        check("the first wallet is open again", s["active"] == id_a and s["unlocked"])

        # ---- send to the second wallet
        opts = w.call("/api/send/options")
        rate = opts["rates"]["normal"]
        live = w.call("/api/send/check", {"recipient": addr_b, "amount": "1.5"})
        check("the guard shows the full address and warns about a new recipient", live["address"] == addr_b and any(x["code"] == "new_recipient" for x in live["warnings"]))
        try:
            w.call("/api/send/check", {"recipient": addr_b.replace("dqbq1", "tqbq1"), "amount": "1"})
            check("an address of another network is not accepted silently", False)
        except ApiError as e:
            check("an address of another network is not accepted silently", e.status == 400, e.message[:80])
        plan = w.call("/api/send/plan", {"recipient": addr_b, "amount": "1.5", "fee_rate": rate})
        check("the review states size, fee, inputs and signing time", plan["size"] > 37000 and plan["inputs"] >= 1 and plan["fee"] > 0 and plan["expected_secs"] > 0 and plan["detail"]["address"] == addr_b,
              f"{plan['size']} bytes, fee {plan['fee']} qubit, {plan['inputs']} input(s), about {plan['expected_secs']} s")
        check("the review says once that the payment is public", "public" in plan["public_notice"])
        outcome, secs, seen = run_plan(w, plan)
        check("the payment was signed, checked and sent", outcome["result"] == "sent" and outcome["fee"] == plan["fee"] and outcome["size"] == plan["size"], outcome.get("message", ""))
        timed("sign_and_send_one_input_s", secs)
        timings["sign_one_input_phases"] = [list(x) for x in seen]
        txid1 = outcome["txid"]
        s = w.state()
        row = next(r for r in s["wallet"]["history"] if r["id"] == txid1)
        check("it shows as pending until a block confirms it", row["state"] in ("pending", "confirmed") and row["amount"] == 150_000_000, row["state"])
        t = time.time()
        s, _ = wait_confirmed(w, txid1)
        timed("send_to_confirmed_s", time.time() - t)
        detail = w.call("/api/history/detail?id=" + txid1)
        check("the detail lists inputs, outputs, fee, size and confirmations", detail["tx"] is not None and len(detail["tx"]["inputs"]) == plan["inputs"] and detail["tx"]["fee"] == plan["fee"] and detail["tx"]["size"] == plan["size"] and detail["row"]["confirmations"] >= 1)
        check("the second time the recipient is known", not any(x["code"] == "new_recipient" for x in w.call("/api/send/check", {"recipient": addr_b, "amount": "1"})["warnings"]))

        # ---- many inputs: real progress, an interruption, and continuing
        s, _ = wait_synced(w)
        coins = sorted(s["wallet"]["coins"], key=lambda c: c["value"])[:6]
        check("six small coins to spend together", len(coins) == 6)
        plan = w.call("/api/send/plan", {"recipient": addr_b, "max": True, "fee_rate": rate, "coins": [c["outpoint"] for c in coins]})
        check("coin control spends exactly the chosen coins", plan["inputs"] == 6 and plan["signatures"] == 6 and plan["size"] > 6 * 37000, f"{plan['size']} bytes")
        sweep_amount = plan["detail"]["amount"]
        pending_before = len([r for r in s["wallet"]["history"] if r["state"] == "pending"])
        outcome, secs, seen = run_plan(w, plan, cancel_after=1)
        # A stop that arrives while the last signatures are being made finds all six made; it
        # still must not send. Either way: interrupted, nothing sent, the plan kept.
        check("signing can be interrupted", outcome["result"] == "interrupted" and 1 <= outcome["done"] <= 6, outcome)
        timings["interrupted_after_signatures"] = outcome["done"]
        s = w.state()
        check("after an interruption nothing was sent and the plan is still there", s["plan"] is not None and s["plan"]["id"] == plan["id"] and len([r for r in s["wallet"]["history"] if r["state"] == "pending"]) == pending_before)
        outcome, secs2, seen2 = run_plan(w, plan, acknowledged=True)
        check("signing continues and the payment is sent", outcome["result"] == "sent" and outcome["size"] == plan["size"], outcome.get("message", ""))
        timed("sign_six_inputs_first_part_s", secs)
        timed("sign_six_inputs_rest_and_send_s", secs2)
        timings["sign_six_inputs_progress"] = [list(x) for x in seen + seen2]
        check("progress came from the signer, input by input", len({d for (_, d, _) in seen + seen2}) >= 3, sorted({d for (_, d, _) in seen + seen2}))
        txid2 = outcome["txid"]
        wait_confirmed(w, txid2)
        s = w.state()
        timings["measured_seconds_per_signature_batch"] = round(s["settings"]["measured_sign_secs"], 2)

        # ---- Q-ID: look up, register (two steps, by itself), update, send to it, renew, transfer
        name = "e2e-" + format(int(time.time()) % 100000, "05d")
        w.wait("name registration to open", lambda s: s["wallet"]["next_height"] >= s["wallet"]["qid"]["open_height"], 600)
        found = w.call("/api/qid/lookup?name=" + name)
        check("the name is available", found["state"] == "available" and found["fee_to_register"] == QBQ, found["text"])
        try:
            w.call("/api/qid/lookup?name=No_Such--Name")
            check("an invalid name is refused", False)
        except ApiError as e:
            check("an invalid name is refused", e.status == 400)
        plan = w.call("/api/qid/plan", {"op": "register", "name": name})
        check("the registration review explains both steps and the fee", plan["kind"] == "name_commit" and len(plan["detail"]["steps"]) == 2 and plan["detail"]["registration_fee"] == QBQ)
        t = time.time()
        outcome, _, _ = run_plan(w, plan)
        check("step 1 (the commitment) was sent", outcome["result"] == "sent", outcome.get("message", ""))
        seen_jobs = []

        def registered(s):
            job = next((j for j in s["qid_jobs"] if j["name"] == name), None)
            if job and (not seen_jobs or seen_jobs[-1] != job["text"]):
                seen_jobs.append(job["text"])
            # The job is marked done a moment before the list of names is refreshed (the wallet
            # file is written in between): both are waited for.
            return (job is not None and job["state"] == "done"
                    and any(n["name"] == name for n in s["wallet"]["names"]))
        s, _ = w.wait("the registration to finish by itself", registered, 1800)
        timed("register_name_two_steps_s", time.time() - t)
        timings["register_name_progress"] = seen_jobs
        mine = next(n for n in s["wallet"]["names"] if n["name"] == name)
        check("the name is registered to this wallet", mine["state"] == "active" and mine["points_to_this_wallet"], f"expires at height {mine['expiry']}")
        check("the wallet waited the required blocks and said so", any("blocks before the name is revealed" in x for x in seen_jobs) or len(seen_jobs) >= 2, f"{len(seen_jobs)} progress texts")
        check("the name is not available any more", w.call("/api/qid/lookup?name=" + name)["state"] == "active")

        plan = w.call("/api/qid/plan", {"op": "update", "name": name, "address": addr_b})
        outcome, _, _ = run_plan(w, plan)
        check("the name's target was changed", outcome["result"] == "sent", outcome.get("message", ""))
        w.wait("the new target to be confirmed", lambda s: next(n for n in s["wallet"]["names"] if n["name"] == name)["target"] == addr_b and not any(r["state"] == "pending" for r in s["wallet"]["history"]), 900)

        live = w.call("/api/send/check", {"recipient": name + ".q", "amount": "0.75"})
        check("the name resolves to the full address through the wallet's own chain view", live["is_name"] and live["address"] == addr_b and "your own DNA" in live["verification"], live["verification"])
        plan = w.call("/api/send/plan", {"recipient": name + ".q", "amount": "0.75", "fee_rate": rate})
        check("the review of a payment to a name shows the address it resolves to", plan["detail"]["name"] == name and plan["detail"]["address"] == addr_b)
        codes = [x["code"] for x in plan["guard"]["warnings"]]
        check("the guard reports what it found about the name", "name_expiring" in codes or "name_history_unknown" in codes or "name_target_changed" in codes, codes)
        outcome, _, _ = run_plan(w, plan, acknowledged=True)
        check("the payment to the name was sent", outcome["result"] == "sent", outcome.get("message", ""))
        txid3 = outcome["txid"]
        wait_confirmed(w, txid3)

        expiry_before = next(n for n in w.state()["wallet"]["names"] if n["name"] == name)["expiry"]
        plan = w.call("/api/qid/plan", {"op": "renew", "name": name})
        check("a renewal carries the name fee", plan["name_fee"] == QBQ)
        outcome, _, _ = run_plan(w, plan)
        check("the renewal was sent", outcome["result"] == "sent", outcome.get("message", ""))
        s, _ = w.wait("the renewal to be confirmed", lambda s: next(n for n in s["wallet"]["names"] if n["name"] == name)["expiry"] > expiry_before, 900)
        check("the renewal moved the expiry", True, f"{expiry_before} -> {next(n for n in s['wallet']['names'] if n['name'] == name)['expiry']}")

        w.wait("no transaction to be pending", lambda s: not any(r["state"] == "pending" for r in s["wallet"]["history"]), 900)
        plan = w.call("/api/qid/plan", {"op": "transfer", "name": name, "address": addr_b})
        check("a transfer needs an explicit confirmation", plan["needs_acknowledgement"])
        try:
            w.call("/api/send/execute", {"id": plan["id"], "acknowledged": False})
            check("a transfer is not signed without the confirmation", False)
        except ApiError as e:
            check("a transfer is not signed without the confirmation", e.status == 400)
        outcome, _, _ = run_plan(w, plan, acknowledged=True)
        check("the transfer was sent", outcome["result"] == "sent", outcome.get("message", ""))
        w.wait("the name to leave this wallet", lambda s: not any(n["name"] == name for n in s["wallet"]["names"]), 900)
        check("the name left the first wallet", True)

        # ---- Light DNA and back, with balances unchanged
        w.call("/api/mining/stop", {})
        w.wait("mining to stop", lambda s: s["miner"]["phase"] == "stopped", 60)
        w.wait("no transaction to be pending", lambda s: not any(r["state"] == "pending" for r in s["wallet"]["history"]), 900)
        s, _ = wait_synced(w)
        w.wait("both nodes to agree", lambda s: node2.info()["height"] == s["chain"]["height"], 120)
        s, _ = wait_synced(w)
        full_view = (s["wallet"]["height"], s["wallet"]["balance"], len(s["wallet"]["history"]))
        dna_pid = s["chain"]["dna"]["pid"]
        check("Full DNA: the wallet's own DNA verified every block", s["chain"]["verification"]["level"] == "full" and s["chain"]["verification"]["title"] == "Your DNA has verified every block itself")
        t = time.time()
        w.call("/api/dna/mode", {"mode": "light", "node": f"http://127.0.0.1:{API_B}"})
        s, _ = wait_synced(w, 300)
        timed("switch_to_light_dna_s", time.time() - t)
        check("Light DNA stopped the wallet's own DNA", s["chain"]["mode"] == "light" and s["chain"]["dna"]["phase"] == "off" and not pid_alive(dna_pid))
        check("Light DNA says what it verifies and what it trusts", s["chain"]["verification"]["title"] == "Light: headers and proofs verified; trusting a node for availability")
        check("the chain data of the DNA was kept", os.path.isdir(os.path.join(DATA, "devnet", "dna")))
        light_view = (s["wallet"]["height"], s["wallet"]["balance"], len(s["wallet"]["history"]))
        check("balances are unchanged in Light DNA", light_view == full_view, f"height {light_view[0]}, available {light_view[1]['available']} qubit")
        # mining and receiving work in Light DNA too: a block mined through the other node is verified here
        w.call("/api/mining/start", {"backend": "cpu", "max_cpu": 50, "threads": 2})
        s, dt = w.wait("a block verified in Light DNA", lambda s: s["wallet"]["height"] is not None and s["wallet"]["height"] > full_view[0], 900)
        timed("light_dna_first_new_block_verified_s", dt)
        check("Light DNA verified new headers itself", s["chain"]["height"] > full_view[0], f"height {s['chain']['height']}")
        w.call("/api/mining/stop", {})
        w.wait("mining to stop", lambda s: s["miner"]["phase"] == "stopped", 60)
        time.sleep(3)
        w.wait("the node Light DNA reads from to be idle", lambda s: node2.info()["height"] == s["chain"]["height"], 120)
        s, _ = wait_synced(w)
        light_view2 = (s["wallet"]["height"], s["wallet"]["balance"], len(s["wallet"]["history"]))
        t = time.time()
        w.call("/api/dna/mode", {"mode": "full"})
        s, _ = w.wait("Full DNA to catch up", lambda s: s["chain"]["mode"] == "full" and s["chain"]["stage"] == "ready" and s["wallet"]["height"] == light_view2[0] and s["chain"]["height"] == light_view2[0], 600)
        timed("switch_back_to_full_dna_s", time.time() - t)
        back_view = (s["wallet"]["height"], s["wallet"]["balance"], len(s["wallet"]["history"]))
        check("balances are unchanged back in Full DNA", back_view == light_view2, f"height {back_view[0]}, available {back_view[1]['available']} qubit")
        check("the wallet's own DNA runs again", s["chain"]["dna"]["phase"] == "running" and pid_alive(s["chain"]["dna"]["pid"]))

        # ---- the second wallet received everything
        w.call("/api/unlock", {"id": id_b, "password": PASSWORD_B})
        s, _ = wait_synced(w)
        expect = 150_000_000 + sweep_amount + 75_000_000
        check("the second wallet received the three payments", s["wallet"]["balance"]["available"] == expect, f"{s['wallet']['balance']['available']} qubit")
        owned = next((n for n in s["wallet"]["names"] if n["name"] == name), None)
        check("the second wallet owns the transferred name", owned is not None and owned["state"] == "active", name)
        kinds = sorted({r["kind"] for r in s["wallet"]["history"]})
        check("its history shows what it received", "received" in kinds, kinds)
        w.call("/api/unlock", {"id": id_a, "password": PASSWORD_A})

        # ---- stop mining, lock, quit: every child process ends
        w.call("/api/mining/start", {"backend": "cpu", "max_cpu": 50, "threads": 2})
        s, _ = w.wait("the miner to run", lambda s: s["miner"]["pid"] is not None and s["miner"]["phase"] != "starting", 60)
        miner_pid, dna_pid = s["miner"]["pid"], s["chain"]["dna"]["pid"]
        t = time.time()
        stopped = w.call("/api/mining/stop", {})
        timed("stop_mining_s", time.time() - t)
        check("the miner stopped in order", stopped["clean"] and not pid_alive(miner_pid))
        w.call("/api/mining/start", {"backend": "cpu", "max_cpu": 50, "threads": 2})
        s, _ = w.wait("the miner to run again", lambda s: s["miner"]["pid"] is not None and s["miner"]["phase"] != "starting", 60)
        miner_pid = s["miner"]["pid"]
        w.call("/api/lock", {})
        s = w.state()
        check("locked: no balance, no history, no address is shown", not s["unlocked"] and s["wallet"] is None)
        check("the miner still runs while the wallet is locked", pid_alive(miner_pid) and s["miner"]["phase"] != "stopped")
        try:
            w.call("/api/send/plan", {"recipient": addr_b, "amount": "1", "fee_rate": rate})
            check("a locked wallet plans nothing", False)
        except ApiError as e:
            check("a locked wallet plans nothing", e.status == 423)
        # ---- the automatic lock: one minute without input, and the wallet locks itself
        w.call("/api/unlock", {"id": id_a, "password": PASSWORD_A})
        w.call("/api/settings", {"auto_lock_minutes": 1})
        t = time.time()
        # Only reading from here on: reading the state is not input.
        s, dt = w.wait("the wallet to lock itself", lambda s: not s["unlocked"], 100, every=2.0)
        timed("auto_lock_after_idle_s", time.time() - t)
        check("the wallet locked itself after a minute without input", 55 <= time.time() - t <= 75 and s["wallet"] is None, f"{time.time() - t:.0f} s")
        check("the miner still runs after the automatic lock", pid_alive(miner_pid))
        # The run leaves the setting as it found it (the default), for whoever uses this data next.
        w.call("/api/settings", {"auto_lock_minutes": 15})
        check("the automatic lock is back at its default", w.state()["settings"]["auto_lock_minutes"] == 15)
        wallet_pid = w.proc.pid
        t = time.time()
        code = w.quit()
        timed("quit_s", time.time() - t)
        w = None
        check("the wallet ended with status 0", code == 0)
        time.sleep(0.5)
        check("the miner is gone", not pid_alive(miner_pid))
        check("the wallet's DNA is gone", not pid_alive(dna_pid))
        check("the wallet is gone", not pid_alive(wallet_pid))
        check("the DNA's ports are closed", not port_open(P2P_A) and not port_open(API_A))
        with open(os.path.join(DATA, "devnet", "wallet.log"), "r", encoding="utf-8") as f:
            text = f.read()
        check("the log says both children ended in order", "wallet_stopped" in text and 'miner="Clean"' in text and 'dna="Clean"' in text)
        check("no password is in the wallet's log", PASSWORD_A not in text and PASSWORD_B not in text)
        with open(os.path.join(DATA, "wallet.stdout.log"), "r", encoding="utf-8", errors="replace") as f:
            printed = f.read()
        check("no password is in what the wallet printed", PASSWORD_A not in printed and PASSWORD_B not in printed)
        check("no word of a recovery phrase is in the log or in what the wallet printed", len(words) >= 24 and not any(x in text or x in printed for x in words), f"{len(words)} words looked for")
        del words
    finally:
        if w is not None:
            try:
                w.quit()
            except Exception as e:  # noqa: BLE001
                log("quit failed:", e)
        code = node2.stop()
        log("second node ended with status", code)
    timed("whole_run_s", time.time() - T0)
    return 0


if __name__ == "__main__":
    status = 1
    try:
        status = main()
    except Exception as e:  # noqa: BLE001
        log("RUN FAILED:", repr(e))
    passed = sum(1 for c in checks if c["ok"])
    failed = len(checks) - passed
    result = {
        "date": time.strftime("%Y-%m-%d"),
        "network": f"devnet (private chain on loopback, ports {P2P_A}-{API_B})",
        "binaries": binaries(),
        "observed": observed,
        "miner": "CPU backend, 2 threads",
        "passed": passed,
        "failed": failed,
        "completed": status == 0,
        "timings": timings,
        "checks": checks,
    }
    os.makedirs(os.path.dirname(RESULT), exist_ok=True)
    with open(RESULT, "w", encoding="utf-8") as f:
        json.dump(result, f, indent=1)
    log(f"\n{passed} checks passed, {failed} failed; completed: {status == 0}")
    log("timings:", json.dumps({k: v for k, v in timings.items() if not isinstance(v, list)}, indent=1))
    sys.exit(0 if status == 0 and failed == 0 else 1)
