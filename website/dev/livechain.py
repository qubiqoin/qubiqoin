"""Puts on a fresh development chain what website/dev/live.py needs to find: payments, a transaction with two
inputs, Q-ID names (one updated, one left to expire) and a payment to a name. Real programs only.

    python website/dev/livenet.py run --fresh        (in another shell)
    python website/dev/livechain.py [THREADS]         wallets, miner, transactions and names; returns when done

Three throwaway wallets (alice, bob, carol) with the fixed test password of live.py, made in
WORK/wallets. The recovery phrase file the wallet insists on is deleted at once, unread. The miner
pays alice. Ports and binaries are livenet.py's. Python standard library only.
"""
import json
import os
import subprocess
import sys
import time
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import livenet          # noqa: E402

API = livenet.api(0)
WALLETS = livenet.WORK / "wallets"
CLI = livenet.BIN / ("qubiqoin-wallet-cli" + livenet.EXE)
PASSWORD = "devnet-test-password-not-a-secret"      # the same throwaway password as live.py


def height():
    try:
        with urllib.request.urlopen(API + "/v1/info", timeout=5) as r:
            return json.loads(r.read().decode("utf-8"))["height"]
    except Exception:
        return -1


def wait_height(h, timeout=7200):
    end = time.time() + timeout
    while time.time() < end:
        if height() >= h:
            return
        time.sleep(3)
    raise SystemExit(f"livechain: height {h} not reached")


def cli(wallet, *args, timeout=300):
    env = dict(os.environ, QUBIQOIN_WALLET_PASSWORD=PASSWORD)
    cmd = [str(CLI), "--network", "devnet", "--wallet", str(WALLETS / f"{wallet}.qbq"), "--node", API, "--json", *args]
    r = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=timeout)
    try:
        return r.returncode, json.loads(r.stdout)
    except ValueError:
        return r.returncode, {"error": (r.stderr or r.stdout).strip()[:300]}


def until(what, wallet, *args, tries=40):
    """Runs a wallet command until it succeeds (funds can be immature or change unconfirmed for a block)."""
    for _ in range(tries):
        code, out = cli(wallet, *args)
        if code == 0:
            print(f"{what}: ok", json.dumps(out)[:160], flush=True)
            return out
        print(f"{what}: not yet ({json.dumps(out)[:160]})", flush=True)
        time.sleep(20)
    raise SystemExit(f"livechain: {what} did not succeed")


def new_wallet(name):
    path, phrase = WALLETS / f"{name}.qbq", WALLETS / f"{name}.phrase"
    if path.is_file():
        return cli(name, "address")[1]["address"]
    WALLETS.mkdir(parents=True, exist_ok=True)
    code, out = cli(name, "new", "--phrase-out", str(phrase), "--birthday", "0")
    phrase.unlink(missing_ok=True)
    if code != 0:
        raise SystemExit("livechain: wallet not created: " + json.dumps(out)[:200])
    return out["address"]


def main():
    threads = sys.argv[1] if len(sys.argv) > 1 else "6"
    alice, bob, carol = new_wallet("alice"), new_wallet("bob"), new_wallet("carol")
    subprocess.run([sys.executable, os.path.join(os.path.dirname(__file__), "livenet.py"), "ctl", "miner-start", alice, threads], check=True)
    wait_height(12)
    if not (livenet.WORK / "livechain-payments.done").is_file():
        until("alice pays carol 3", "alice", "send", carol, "3", "--yes")
        until("alice pays carol 3 again", "alice", "send", carol, "3", "--yes")
        until("alice pays bob 4", "alice", "send", bob, "4", "--yes")
        wait_height(height() + 2)
        until("carol pays bob 5 (two inputs)", "carol", "send", bob, "5", "--yes")
        (livenet.WORK / "livechain-payments.done").write_text("done", encoding="utf-8")
    # a pre-commitment carries the name fee: carol needs more than her change
    until("alice pays carol 4", "alice", "send", carol, "4", "--yes")
    wait_height(height() + 2)
    tag = str(int(time.time()) % 100000)
    named, short = f"carol-{tag}", f"demo-{tag}"
    until(f"carol commits {named} with bob as target", "carol", "name", "commit", named, "--target", bob, "--yes")
    until(f"bob commits {short}", "bob", "name", "commit", short, "--yes")
    wait_height(height() + 3)
    until(f"carol registers {named}", "carol", "name", "register", named, "--target", bob, "--yes")
    until(f"bob registers {short}", "bob", "name", "register", short, "--yes")
    wait_height(height() + 2)
    until(f"carol points {named} to her own address", "carol", "name", "update", named, "--target", carol, "--yes")
    wait_height(height() + 2)
    until(f"alice pays {named}.q", "alice", "send", named + ".q", "0.5", "--yes")
    (livenet.WORK / "livechain.json").write_text(json.dumps({"alice": alice, "bob": bob, "carol": carol, "names": [named, short]}), encoding="utf-8")
    print("livechain: done at height", height(), flush=True)


if __name__ == "__main__":
    main()
