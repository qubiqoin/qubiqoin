"""Records what the guides of the documentation show: the programs' own --help texts and real
sessions on a development network. Nothing in website/data/help or website/data/recorded is
typed by hand; the guides include these files, and check.py compares every option a guide
uses with the recorded --help text.

    python website/dev/livenet.py run            (in another shell: the two devnet nodes; a miner must be running)
    python website/dev/record.py help            --help of the four programs and of the wallet's subcommands
    python website/dev/record.py node            a third node joins, answers on its API, is stopped by `stop`
    python website/dev/record.py miner           device list and the first events of the running miner
    python website/dev/record.py cli             the command-line wallet: create, receive, send, a Q-ID name, backup
    python website/dev/record.py name            only the Q-ID part of the above, with the wallet the cli step made
    python website/dev/record.py walletd         the wallet daemon: unlock, deposit, confirmations, withdrawal, a mining payout
    python website/dev/record.py all

Set QBQ_DOC_BIN_DIR to record and check a specific release. The default is .local/wt-target/release.
Network: devnet on loopback, ports
42700 to 42719. Wallets made here are throwaway test wallets with a fixed test password; a
recovery phrase is written by the wallet to a file only its owner can read (the only way the
program offers without a terminal), and that file is deleted before anything else happens. No
phrase, no cookie and no password is written into any recorded file: every recorded text is
searched for them before it is saved.

A hexadecimal string of more than 200 characters is cut and the cut is marked (shorten()).

Recorded on Windows. In the recorded commands the program names are written without ".exe"
and the directory of this run is written as "devnet", so that the lines read the same on any
system; the outputs are what the programs printed, with the same two replacements.
"""
import base64
import json
import os
import pathlib
import re
import subprocess
import sys
import time
import urllib.error
import urllib.request

DEV = pathlib.Path(__file__).resolve().parent
WEBSITE = DEV.parent
REPO = WEBSITE.parent
sys.path.insert(0, str(DEV))

import livenet          # noqa: E402

BIN = pathlib.Path(os.environ.get("QBQ_DOC_BIN_DIR") or livenet.BIN).resolve()
WORK = livenet.WORK
EXE = livenet.EXE
HELP = WEBSITE / "data" / "help"
OUT = WEBSITE / "data" / "recorded"
API = livenet.api(0)
PASSWORD = "devnet-test-password-not-a-secret"
DAEMON_PASSPHRASE = PASSWORD
DOC_NODE = {"p2p": 42712, "api": 42713}
WALLETD_PORT = 42715
SECRETS = []            # texts that must never reach a recorded file (cookie values)


def program(name):
    return str(BIN / (name + EXE))


def clean(text):
    """The two replacements named in the module text, and a last look for anything secret."""
    text = text.replace("\r\n", "\n")
    for exe in ("qubiqoind", "qubiqoin-miner", "qubiqoin-walletd", "qubiqoin-wallet-cli"):
        text = text.replace(exe + ".exe", exe)
    for root in (str(WORK).replace("\\", "\\\\"), str(WORK), str(WORK).replace("\\", "/")):
        text = text.replace(root, "devnet")
    # what follows the directory of this run is written with forward slashes
    text = re.sub(r"devnet[\\/][A-Za-z0-9._\\/-]*", lambda m: re.sub(r"[\\/]+", "/", m.group(0)), text)
    for secret in SECRETS + [PASSWORD]:
        if secret and secret in text:
            raise SystemExit("record: a secret would have been written into a recorded file; nothing was saved")
    if re.search(r"(?m)^\s*\d{1,2}[.:)]?\s+[a-z]{3,8}\s*$", text) and len(re.findall(r"(?m)^\s*\d{1,2}[.:)]?\s+[a-z]{3,8}\s*$", text)) >= 12:
        raise SystemExit("record: a text looks like a numbered recovery phrase; nothing was saved")
    return text.strip("\n") + "\n"


def shorten(text):
    """A hexadecimal string of more than 200 characters (a whole transaction, a signed message) is cut to its first 64
    characters, and the cut is marked with the full length. Nothing else in a recorded text is changed."""
    return re.sub(r'"([0-9a-f]{64})[0-9a-f]{137,}"', lambda m: f'"{m.group(1)}... ({len(m.group(0)) - 2:,} hexadecimal characters in all; shortened here)"', text)


def save(name, text, folder=OUT):
    folder.mkdir(parents=True, exist_ok=True)
    (folder / f"{name}.txt").write_text(shorten(clean(text)), encoding="utf-8", newline="\n")
    print("recorded", name, flush=True)


def run(args, env=None, timeout=300):
    r = subprocess.run(args, capture_output=True, text=True, timeout=timeout, env=env)
    return r.returncode, (r.stdout + r.stderr)


def get(path, base=API):
    try:
        with urllib.request.urlopen(base + path, timeout=8) as r:
            return json.loads(r.read().decode("utf-8"))
    except Exception:
        return None


def height():
    info = get("/v1/info")
    return info["height"] if info else -1


def wait_blocks(n, timeout=1500):
    """Waits until the chain is n blocks higher. Returns the new height."""
    start, end = height(), time.time() + timeout
    while time.time() < end:
        if height() >= start + n:
            return height()
        time.sleep(2)
    raise SystemExit(f"record: the chain did not grow by {n} blocks in {timeout} s; is the miner running?")


def shown(args):
    """A command line as a reader types it."""
    out = []
    for a in args:
        a = clean(str(a)).strip()
        out.append('"' + a + '"' if re.search(r"\s", a) else a)
    out[0] = pathlib.PurePosixPath(out[0].replace("\\", "/")).name
    return " ".join(out)


# ------------------------------------------------------------------ --help

def record_help():
    cli = program("qubiqoin-wallet-cli")
    targets = {
        "qubiqoind": [program("qubiqoind"), "--help"],
        "qubiqoin-miner": [program("qubiqoin-miner"), "--help"],
        "qubiqoin-walletd": [program("qubiqoin-walletd"), "--help"],
        "qubiqoin-wallet-cli": [cli, "--help"],
    }
    for sub in ("new", "restore", "address", "mining-address", "balance", "sync", "history", "send", "send-many", "bump-fee", "utxos", "backup",
                "sign-message", "verify-message", "info"):
        targets[f"qubiqoin-wallet-cli {sub}"] = [cli, sub, "--help"]
    for group, subs in (("descriptor", ("key", "multi", "import", "export", "list")), ("psqt", ("create", "inspect", "sign", "combine", "finalize", "broadcast")),
                        ("name", ("commit", "register", "update", "transfer", "renew", "list", "resolve", "offer", "accept"))):
        targets[f"qubiqoin-wallet-cli {group}"] = [cli, group, "--help"]
        for sub in subs:
            targets[f"qubiqoin-wallet-cli {group} {sub}"] = [cli, group, sub, "--help"]
    for name, args in targets.items():
        code, text = run(args)
        if code != 0:
            raise SystemExit(f"record: {name} --help ended with status {code}")
        # Strip only the padding left by the CLI formatter at line ends.
        save(name.replace(" ", "_"), re.sub(r"[ \t]+$", "", text, flags=re.M), HELP)
    code, text = run([program("qubiqoind"), "--version"])
    save("versions", "\n".join(run([program(p), "--version"])[1].strip() for p in ("qubiqoind", "qubiqoin-miner", "qubiqoin-walletd", "qubiqoin-wallet-cli")), HELP)


# ------------------------------------------------------------------ a node

def headers_of(base, path, origin, extra=None):
    """One GET with an Origin header, as a browser on that page sends it: the status line, the headers and the body."""
    sent = {"Origin": origin, **(extra or {})}
    req = urllib.request.Request(base + path, headers=sent)
    try:
        with urllib.request.urlopen(req, timeout=8) as r:
            status, reason, heads, body = r.status, r.reason, r.headers.items(), r.read().decode("utf-8")
    except urllib.error.HTTPError as e:
        status, reason, heads, body = e.code, e.reason, e.headers.items(), e.read().decode("utf-8")
    lines = [f"GET {base}{path}"] + [f"{k}: {v}" for k, v in sent.items()] + ["", f"HTTP/1.1 {status} {reason}"]
    lines += [f"{k.lower()}: {v}" for k, v in heads if k.lower() not in ("date", "connection")]
    return "\n".join(lines + ["", body, ""])


def record_node():
    data = WORK / "docnode"
    if data.exists():
        import shutil
        shutil.rmtree(data, ignore_errors=True)
    data.mkdir(parents=True)
    log = WORK / "docnode.log"
    log.unlink(missing_ok=True)
    args = [program("qubiqoind"), "--network", "devnet", "--data-dir", str(data), "--listen", f"127.0.0.1:{DOC_NODE['p2p']}",
            "--rpc", f"127.0.0.1:{DOC_NODE['api']}", "--peer", f"127.0.0.1:{livenet.NODES[0]['p2p']}", "--no-seeds", "--allow-private-peers", "--stdin-control"]
    base = f"http://127.0.0.1:{DOC_NODE['api']}"
    with open(log, "ab") as out:
        p = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=out, stderr=subprocess.STDOUT, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        try:
            t0, synced = time.time(), None
            while time.time() - t0 < 120:
                info = get("/v1/info", base)
                if info and info["height"] >= height() and info["height"] > 0:
                    synced = time.time() - t0
                    break
                time.sleep(0.5)
            if synced is None:
                raise SystemExit("record: the new node did not synchronise")
            time.sleep(2)
            info = get("/v1/info", base)
            own = get("/v1/node/self", base)
            text = f"$ {shown(args)}\n"
            save("node-start", text + "".join(log.read_text(encoding="utf-8", errors="replace").splitlines(keepends=True)[:14]))
            save("node-info", f"$ curl http://127.0.0.1:{DOC_NODE['api']}/v1/info\n" + json.dumps(info, indent=2))
            save("node-self", f"$ curl http://127.0.0.1:{DOC_NODE['api']}/v1/node/self\n" + json.dumps(own, indent=2))
            save("node-sync-time", f"{info['height']} blocks in {synced:.1f} s")
            save("node-headers", headers_of(base, "/v1/supply", "http://127.0.0.1:8802") + "\n" + headers_of(base, "/v1/supply", "https://example.org")
                 + "\n" + headers_of(base, "/v1/supply", "https://example.org", {"X-Real-IP": "203.0.113.7"}))
            before = len(log.read_text(encoding="utf-8", errors="replace").splitlines())
            t1 = time.time()
            p.stdin.write(b"stop\n")
            p.stdin.flush()
            code = p.wait(timeout=60)
            tail = log.read_text(encoding="utf-8", errors="replace").splitlines()[before:]
            save("node-stop", "stop\n" + "\n".join(tail[-8:]) + f"\n(exit status {code}, {time.time() - t1:.1f} s after the line `stop`)")
        finally:
            if p.poll() is None:
                p.kill()
    refused = [program("qubiqoind"), "--network", "mainnet", "--data-dir", str(WORK / "mainnet-refusal"), "--no-seeds"]
    code, text = run(refused)
    save("node-mainnet-refused", f"$ {shown(refused)}\n" + text.strip() + f"\n(exit status {code})")


# ------------------------------------------------------------------ the miner

def record_miner():
    code, text = run([program("qubiqoin-miner"), "--list-devices"])
    save("miner-list-devices", "$ qubiqoin-miner --list-devices\n" + text)
    log = (WORK / "miner.log").read_text(encoding="utf-8", errors="replace").splitlines()
    # the log holds every miner this network has had; the events of the one that runs now start at its last "started" line
    starts = [i for i, line in enumerate(log) if '"event":"started"' in line]
    log = log[starts[-1]:] if starts else log
    seen, lines = set(), []
    for line in log:
        try:
            event = json.loads(line)
        except ValueError:
            continue
        kind = event.get("event")
        key = (kind, event.get("state"), event.get("result"))
        if key not in seen and kind in ("started", "device", "state", "dataset", "share", "block", "hashrate", "stopped"):
            seen.add(key)
            lines.append(line)
    # the command line of the miner that wrote these events, read from the running process
    code, text = run(["powershell", "-NoProfile", "-Command", "(Get-CimInstance Win32_Process -Filter \"Name='qubiqoin-miner.exe'\" | Select-Object -First 1).CommandLine"])
    line = text.strip().replace('"', "")
    at = line.find("qubiqoin-miner")
    if code != 0 or at < 0:
        raise SystemExit("record: no miner process is running")
    line = "qubiqoin-miner " + line[at:].split(" ", 1)[1]
    save("miner-events", "$ " + clean(line) + "\n".join(lines[:10]))


# ------------------------------------------------------------------ the command-line wallet

def cli(wallet, *args, json_out=False, timeout=300):
    env = dict(os.environ, QUBIQOIN_WALLET_PASSWORD=PASSWORD)
    cmd = [program("qubiqoin-wallet-cli"), "--network", "devnet", "--wallet", str(WORK / "wallets" / f"{wallet}.qbq"), "--node", API,
           *(["--json"] if json_out else []), *args]
    t0 = time.time()
    code, text = run(cmd, env=env, timeout=timeout)
    return cmd, code, text, time.time() - t0


def new_wallet(name):
    """Creates a throwaway wallet. The phrase file the program insists on is deleted at once and never read."""
    path = WORK / "wallets" / f"{name}.qbq"
    phrase = WORK / "wallets" / f"{name}.phrase"
    for f in (path, phrase):
        f.unlink(missing_ok=True)
    cmd, code, text, _ = cli(name, "new", "--phrase-out", str(phrase), "--birthday", "0", json_out=True)
    phrase.unlink(missing_ok=True)
    if code != 0 or phrase.exists():
        raise SystemExit("record: the wallet could not be created: " + text[:200])
    return cmd, text


def step(lines, cmd, text, note=None):
    lines.append("$ " + shown(cmd))
    lines.append(text.strip("\n"))
    if note:
        lines.append(note)
    lines.append("")


def record_cli():
    out = []
    cmd, text = new_wallet("carol")
    step(out, cmd, text)
    save("cli-new", "\n".join(out))
    address = json.loads(text)["address"]

    out = []
    cmd, _, text, _ = cli("carol", "address", "--label", "savings")
    step(out, cmd, text)
    cmd, _, text, _ = cli("carol", "balance")
    step(out, cmd, text)
    save("cli-address-balance", "\n".join(out))

    _, code, text, _ = cli("alice", "send", address, "6", "--yes", json_out=True)
    if code != 0:
        raise SystemExit("record: the funding payment failed: " + text[:300])
    wait_blocks(2)

    out = []
    bob = json.loads(cli("bob", "address", json_out=True)[2])["address"]
    cmd, code, text, took = cli("carol", "send", bob, "1.25", "--yes")
    step(out, cmd, text, f"(the whole command took {took:.1f} s on this machine, with a miner running on six cores)")
    save("cli-send", "\n".join(out))
    out = []
    cmd, _, text, _ = cli("carol", "history", "--limit", "3")
    step(out, cmd, text)
    save("cli-history", "\n".join(out))

    # right after a payment its change is not in a block yet, and the wallet does not spend unconfirmed change
    out = []
    cmd, _, text, _ = cli("carol", "balance")
    step(out, cmd, text)
    save("cli-balance-after-send", "\n".join(out))
    wait_blocks(1)
    record_name()

    out = []
    cmd, _, text, _ = cli("carol", "utxos")
    step(out, cmd, text)
    save("cli-utxos", "\n".join(out))
    out = []
    cmd, _, text, _ = cli("carol", "info")
    step(out, cmd, text)
    save("cli-info", "\n".join(out))
    out = []
    backup = WORK / "wallets" / "carol-backup.qbq"
    backup.unlink(missing_ok=True)
    cmd, _, text, _ = cli("carol", "backup", str(backup))
    step(out, cmd, text)
    cmd, _, text, _ = cli("carol", "backup", str(backup))
    step(out, cmd, text, "(a backup never overwrites a file)")
    save("cli-backup", "\n".join(out))


def record_name():
    """A Q-ID name with the command-line wallet: pre-commitment, the refusal while it is too young, registration, lookup."""
    out = []
    name = "carol-" + str(int(time.time()) % 100000)
    cmd, code, text, _ = cli("carol", "name", "commit", name, "--yes")
    if code != 0:
        raise SystemExit("record: the pre-commitment failed: " + text[:300])
    step(out, cmd, text)
    cmd, _, text, _ = cli("carol", "name", "register", name, "--yes")
    step(out, cmd, text, "(refused: the pre-commitment is not in a block yet)")
    wait_blocks(1)
    cmd, _, text, _ = cli("carol", "name", "register", name, "--yes")
    step(out, cmd, text, "(refused: the pre-commitment is in a block, and too young)")
    wait_blocks(2)
    cmd, code, text, _ = cli("carol", "name", "register", name, "--yes")
    if code != 0:
        raise SystemExit("record: the registration failed: " + text[:300])
    step(out, cmd, text)
    wait_blocks(1)
    cmd, _, text, _ = cli("carol", "name", "list")
    step(out, cmd, text)
    cmd, _, text, _ = cli("bob", "name", "resolve", name)
    step(out, cmd, text)
    cmd, _, text, _ = cli("bob", "send", name + ".q", "0.5", "--yes")
    step(out, cmd, text, "(a payment to the name shows the address it resolved to)")
    save("cli-name", "\n".join(out))
    (WORK / "docs-name.txt").write_text(name)


# ------------------------------------------------------------------ the wallet daemon

class Daemon:
    def __init__(self):
        self.data = WORK / "walletd"
        if self.data.exists():
            import shutil
            shutil.rmtree(self.data, ignore_errors=True)
        self.data.mkdir(parents=True)
        self.log = WORK / "walletd.log"
        self.log.unlink(missing_ok=True)
        self.args = [program("qubiqoin-walletd"), "--network", "devnet", "--datadir", str(self.data), "--wallet", str(WORK / "wallets" / "hot.qbq"),
                     "--node", API, "--rpcport", str(WALLETD_PORT), "--stdin-control"]
        self.out = open(self.log, "ab")
        self.p = subprocess.Popen(self.args, stdin=subprocess.PIPE, stdout=self.out, stderr=subprocess.STDOUT, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        end = time.time() + 60
        while time.time() < end and not (self.data / ".cookie").is_file():
            time.sleep(0.2)
        cookie = (self.data / ".cookie").read_text().strip()
        SECRETS.append(cookie.split(":", 1)[1])
        SECRETS.append(base64.b64encode(cookie.encode()).decode())
        self.auth = "Basic " + base64.b64encode(cookie.encode()).decode()
        self.id = 0

    def call(self, method, *params, timeout=120):
        self.id += 1
        body = json.dumps({"jsonrpc": "2.0", "id": self.id, "method": method, "params": list(params)})
        req = urllib.request.Request(f"http://127.0.0.1:{WALLETD_PORT}/", data=body.encode(), headers={"Authorization": self.auth, "Content-Type": "application/json"})
        t0 = time.time()
        try:
            with urllib.request.urlopen(req, timeout=timeout) as r:
                status, text = r.status, r.read().decode("utf-8")
        except urllib.error.HTTPError as e:
            status, text = e.code, e.read().decode("utf-8")
        self.last_text = text
        return body, status, json.loads(text) if text else None, time.time() - t0

    def stop(self):
        self.p.stdin.write(b"stop\n")
        self.p.stdin.flush()
        code = self.p.wait(timeout=60)
        self.out.close()
        return code


class _Raw(str):
    """A number exactly as the daemon wrote it (amounts carry eight fractional digits; a float would drop them)."""


def _pretty(v, depth=0):
    pad, inner = "  " * depth, "  " * (depth + 1)
    if isinstance(v, _Raw):
        return str(v)
    if isinstance(v, dict):
        return "{}" if not v else "{\n" + ",\n".join(inner + json.dumps(k) + ": " + _pretty(x, depth + 1) for k, x in v.items()) + "\n" + pad + "}"
    if isinstance(v, list):
        return "[]" if not v else "[\n" + ",\n".join(inner + _pretty(x, depth + 1) for x in v) + "\n" + pad + "]"
    return json.dumps(v)


def pretty(text):
    return _pretty(json.loads(text, parse_float=_Raw, parse_int=_Raw)) if text else "(empty body)"


def rpc(lines, d, method, *params, note=None, hide=None):
    body, status, answer, took = d.call(method, *params)
    if hide:
        body = body.replace(hide, "<the wallet's passphrase>")
    lines.append("--> " + body)
    lines.append(f"<-- HTTP {status}")
    lines.append(pretty(d.last_text))
    if note:
        lines.append(note.format(took=took))
    lines.append("")
    return answer


def record_walletd():
    cmd, text = new_wallet("hot")
    d = Daemon()
    try:
        out = ["$ " + shown(cmd), text.strip(), "", "$ " + shown(d.args)]
        end = time.time() + 30
        while time.time() < end and "ready" not in d.log.read_text(encoding="utf-8", errors="replace"):
            time.sleep(0.2)
        out += [line for line in d.log.read_text(encoding="utf-8", errors="replace").splitlines() if "ready" in line][:1]
        save("walletd-start", "\n".join(out))

        out = []
        rpc(out, d, "getwalletinfo")
        rpc(out, d, "walletpassphrase", DAEMON_PASSPHRASE, 3600, hide=DAEMON_PASSPHRASE)
        save("walletd-unlock", "\n".join(out))

        out = []
        deposit = rpc(out, d, "getnewaddress", "customer-1")["result"]
        save("walletd-address", "\n".join(out))

        # a customer pays in: the payment is made with another wallet, as a customer would
        _, code, text, _ = cli("alice", "send", deposit, "2.5", "--yes", json_out=True)
        if code != 0:
            raise SystemExit("record: the deposit could not be sent: " + text[:300])
        deposit_txid = json.loads(text)["txid"]
        out = [f"(a customer's wallet pays 2.5 QBQ to {deposit}; its transaction id is {deposit_txid})", ""]
        first = rpc(out, d, "listsinceblock", note="(asked right after the payment was broadcast: it is not in a block yet, and the daemon lists nothing unconfirmed)")
        seen_one = seen_two = False
        end = time.time() + 1500
        cursor = first["result"]["lastblock"]
        while time.time() < end and not seen_two:
            time.sleep(4)
            _, _, answer, _ = d.call("listsinceblock", cursor, 2)
            entries = [e for e in answer["result"]["transactions"] if e.get("txid") == deposit_txid]
            if entries and entries[0]["confirmations"] == 1 and not seen_one:
                seen_one = True
                rpc(out, d, "listsinceblock", cursor, 2, note="(one confirmation: listed, not yet credited by an exchange that waits for two)")
            if entries and entries[0]["confirmations"] >= 2:
                seen_two = True
                last = rpc(out, d, "listsinceblock", cursor, 2, note="(two confirmations: credit it, and store `lastblock` for the next call)")
                cursor = last["result"]["lastblock"]
        if not seen_two:
            raise SystemExit("record: the deposit did not confirm")
        rpc(out, d, "listsinceblock", cursor, 2, note="(the next poll, with the stored `lastblock`: nothing new)")
        save("walletd-deposit", "\n".join(out))

        out = []
        rpc(out, d, "getbalances")
        rpc(out, d, "listunspent", 1)
        save("walletd-balance", "\n".join(out))

        out = []
        bob = json.loads(cli("bob", "address", json_out=True)[2])["address"]
        sent = rpc(out, d, "sendtoaddress", bob, "1.00000000", note="(request to response: {took:.2f} s on this machine, one input, with a miner running on six cores)")
        txid = sent["result"]
        rpc(out, d, "gettransaction", txid)
        wait_blocks(2)
        rpc(out, d, "gettransaction", txid, note="(asked again later: the transaction is in a block)")
        save("walletd-withdrawal", "\n".join(out))

        # a mining payout to an address of the daemon's wallet: created by consensus, not a transaction
        out = []
        mining = rpc(out, d, "getnewaddress", "mining")["result"]
        subprocess.run([sys.executable, str(DEV / "livenet.py"), "ctl", "miner-stop"], capture_output=True)
        subprocess.run([sys.executable, str(DEV / "livenet.py"), "ctl", "miner-start", mining, "6"], capture_output=True)
        out.append(f"(the miner is now started with --address {mining})")
        out.append("")
        try:
            end, seen_imm, seen_gen = time.time() + 2400, False, False
            while time.time() < end and not seen_gen:
                time.sleep(5)
                _, _, answer, _ = d.call("listsinceblock", cursor, 1)
                rewards = [e for e in answer["result"]["transactions"] if e.get("generated")]
                if rewards and not seen_imm and any(e["category"] == "immature" for e in rewards):
                    seen_imm = True
                    rpc(out, d, "listsinceblock", cursor, 1, note="(the first payout: category immature, generated true; its txid is the id of the payout outpoint, not of a transaction)")
                    rpc(out, d, "gettransaction", [e for e in rewards if e["category"] == "immature"][0]["txid"], note="(no `hex`: there is no transaction to show)")
                    rpc(out, d, "getbalances")
                if rewards and any(e["category"] == "generate" for e in rewards):
                    seen_gen = True
                    e = [e for e in rewards if e["category"] == "generate"][0]
                    rpc(out, d, "gettransaction", e["txid"], note="(after the maturity of the network, 2 blocks on devnet and 100 on mainnet: category generate, spendable)")
                    rpc(out, d, "getbalances")
            if not seen_gen:
                raise SystemExit("record: no mining payout matured in time")
        finally:
            alice = json.loads(cli("alice", "mining-address", json_out=True)[2])["address"]
            subprocess.run([sys.executable, str(DEV / "livenet.py"), "ctl", "miner-stop"], capture_output=True)
            subprocess.run([sys.executable, str(DEV / "livenet.py"), "ctl", "miner-start", alice, "6"], capture_output=True)
        save("walletd-mining-payout", "\n".join(out))

        out = []
        rpc(out, d, "walletlock")
        rpc(out, d, "sendtoaddress", bob, "0.50000000", note="(locked: the daemon holds no key and refuses to send)")
        rpc(out, d, "getbalance")
        save("walletd-lock", "\n".join(out))
    finally:
        code = d.stop()
    save("walletd-stop", f"stop\n(exit status {code}; the cookie file is removed: {not (d.data / '.cookie').exists()})")


def main():
    what = sys.argv[1:] or ["all"]
    if get("/v1/info") is None and set(what) - {"help"}:
        raise SystemExit("record: the devnet node does not answer. Start it: python website/dev/livenet.py run")
    if what == ["shorten"]:         # apply the rule for long hexadecimal strings to files recorded before it existed
        for f in sorted(OUT.glob("*.txt")):
            text = f.read_text(encoding="utf-8")
            if shorten(text) != text:
                f.write_text(shorten(text), encoding="utf-8", newline="\n")
                print("shortened", f.name)
        return
    steps = {"help": record_help, "node": record_node, "miner": record_miner, "cli": record_cli, "name": record_name, "walletd": record_walletd}
    for name in ([k for k in steps if k != "name"] if "all" in what else what):
        steps[name]()


if __name__ == "__main__":
    main()
