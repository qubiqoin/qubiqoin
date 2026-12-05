"""Shared helpers for the wallet's end-to-end run and its screenshots.

Everything here talks to the wallet the way its own page does: the local
server on 127.0.0.1, the session token in a header. The token is read from the
session file the wallet writes into its own data directory; it is never
printed. Passwords used here are fake and exist only for the test wallets on
the private Devnet of this computer.
"""

import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
# The release binaries the run starts. By default the workspace's own target/release. When
# those files are in use by someone else's processes (a running program cannot be replaced
# on Windows), the same sources are built into another directory and named here.
BIN = os.environ.get("QUBIQOIN_WALLET_TEST_BIN_DIR") or os.path.join(ROOT, "target", "release")
WORK = os.path.join(ROOT, ".local", "devnet", "wallet-app")

# Ports of a run, all inside 42700-42799. The base can be moved (in steps that keep every
# port inside the range) when someone else's test is using the default ones.
PORT_BASE = int(os.environ.get("QUBIQOIN_WALLET_TEST_PORT_BASE", "42700"))
if not 42700 <= PORT_BASE <= 42748:
    raise SystemExit("QUBIQOIN_WALLET_TEST_PORT_BASE must be between 42700 and 42748")
P2P_A, API_A = PORT_BASE, PORT_BASE + 1            # the wallet's own DNA
P2P_B, API_B = PORT_BASE + 10, PORT_BASE + 11      # the second node (Light DNA reads from it)
P2P_F, API_F = PORT_BASE + 30, PORT_BASE + 31      # the wallet in screenshot-fixture mode
P2P_M, API_M = PORT_BASE + 40, PORT_BASE + 41      # the wallet on mainnet (it starts no DNA)

# Obviously fake. Test wallets on a private Devnet only.
PASSWORD_A = "test-only-not-a-real-password-A1"
PASSWORD_B = "test-only-not-a-real-password-B2"

NO_WINDOW = 0x08000000 if os.name == "nt" else 0


def exe(name):
    return os.path.join(BIN, name + (".exe" if os.name == "nt" else ""))


def binaries():
    """What was run: the directory, and size and SHA-256 of the three programs."""
    import hashlib
    out = {"directory": os.path.relpath(BIN, ROOT).replace(os.sep, "/"), "profile": "release"}
    try:
        head = subprocess.run(["git", "-C", ROOT, "rev-parse", "HEAD"], capture_output=True, text=True,
                              creationflags=NO_WINDOW).stdout.strip()
    except OSError:
        head = ""
    out["source"] = {"commit": head, "note": "the working tree at that commit; apps/qubiqoin-wallet itself is not committed"}
    for name in ("qubiqoin-wallet", "qubiqoind", "qubiqoin-miner"):
        with open(exe(name), "rb") as f:
            data = f.read()
        out[name] = {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}
    return out


class ApiError(Exception):
    def __init__(self, status, message):
        super().__init__(f"{status}: {message}")
        self.status = status
        self.message = message


class Wallet:
    """A running qubiqoin-wallet process and its local API."""

    def __init__(self, data_dir, network="devnet", extra=(), dna_api=API_A, dna_p2p=P2P_A, log_name="wallet",
                 dev=False):
        self.data_dir = data_dir
        self.net_dir = os.path.join(data_dir, network)
        os.makedirs(data_dir, exist_ok=True)
        session = os.path.join(self.net_dir, "wallet-instance.url")
        if os.path.exists(session):
            os.remove(session)
        self.out = open(os.path.join(data_dir, log_name + ".stdout.log"), "wb")
        binary = exe("qubiqoin-wallet")
        env = None
        if dev:
            # Development only: the debug build of the wallet serving the page's files from the
            # source tree, with the release DNA and miner. Never used for the recorded run.
            binary = os.path.join(ROOT, "target", "debug", "qubiqoin-wallet.exe")
            env = dict(os.environ, QUBIQOIN_WALLET_DEV_BIN_DIR=BIN,
                       QUBIQOIN_WALLET_DEV_UI_DIR=os.path.join(ROOT, "apps", "qubiqoin-wallet", "ui"))
        args = [binary, "--network", network, "--data-dir", data_dir, "--headless",
                "--dna-api-port", str(dna_api), "--dna-p2p-port", str(dna_p2p), *extra]
        self.proc = subprocess.Popen(args, stdout=self.out, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                                     creationflags=NO_WINDOW, env=env)
        deadline = time.time() + 30
        while not os.path.exists(session):
            if self.proc.poll() is not None:
                raise RuntimeError("the wallet ended at once; see " + self.out.name)
            if time.time() > deadline:
                raise RuntimeError("the wallet did not start listening")
            time.sleep(0.1)
        time.sleep(0.2)
        with open(session, "r", encoding="utf-8") as f:
            url = f.read().strip()
        self.origin, self.token = url.split("/#", 1)
        # What a browser is given: the token in the fragment.
        self.page_url = url

    def call(self, path, body=None, timeout=180):
        data = None if body is None else json.dumps(body).encode()
        req = urllib.request.Request(self.origin + path, data=data, method="GET" if body is None else "POST")
        req.add_header("x-qbq-token", self.token)
        if body is not None:
            req.add_header("content-type", "application/json")
            req.add_header("origin", self.origin)
        try:
            with urllib.request.urlopen(req, timeout=timeout) as r:
                return json.loads(r.read().decode() or "{}")
        except urllib.error.HTTPError as e:
            text = e.read().decode(errors="replace")
            try:
                message = json.loads(text).get("error", text)
            except ValueError:
                message = text
            raise ApiError(e.code, message) from None

    def state(self):
        return self.call("/api/state")

    def wait(self, what, test, timeout=180, every=0.5):
        """Polls the state until test(state) is true; returns (state, seconds)."""
        start = time.time()
        last = None
        while time.time() - start < timeout:
            last = self.state()
            if test(last):
                return last, time.time() - start
            time.sleep(every)
        raise TimeoutError(f"timed out after {timeout} s waiting for: {what}")

    def quit(self, timeout=60):
        """Asks the wallet to quit and waits for the process to end."""
        try:
            self.call("/api/quit", {})
        except Exception:
            pass
        try:
            self.proc.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            raise RuntimeError("the wallet did not end after Quit")
        finally:
            self.out.close()
        return self.proc.returncode


class Node:
    """A separate qubiqoind (the node Light DNA reads from in the run)."""

    def __init__(self, data_dir, api=API_B, p2p=P2P_B, peers=()):
        os.makedirs(data_dir, exist_ok=True)
        self.api = f"http://127.0.0.1:{api}"
        self.err = open(os.path.join(data_dir, "node.stderr.log"), "wb")
        args = [exe("qubiqoind"), "--network", "devnet", "--data-dir", os.path.join(data_dir, "chain"),
                "--rpc", f"127.0.0.1:{api}", "--listen", f"127.0.0.1:{p2p}", "--no-seeds", "--allow-private-peers",
                "--log-level", "warn", "--stdin-control"]
        for p in peers:
            args += ["--peer", p]
        self.proc = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.err,
                                     creationflags=NO_WINDOW)
        line = self.proc.stdout.readline().decode(errors="replace")
        if "qubiqoind ready" not in line:
            raise RuntimeError("the second node did not start: " + line)

    def info(self):
        with urllib.request.urlopen(self.api + "/v1/info", timeout=10) as r:
            return json.loads(r.read().decode())

    def stop(self):
        code = None
        try:
            self.proc.stdin.write(b"stop\n")
            self.proc.stdin.flush()
            code = self.proc.wait(timeout=30)
        except Exception:
            self.proc.kill()
        self.err.close()
        return code


def pid_alive(pid):
    if not pid:
        return False
    if os.name == "nt":
        out = subprocess.run(["tasklist", "/FI", f"PID eq {pid}", "/NH", "/FO", "CSV"], capture_output=True, text=True,
                             creationflags=NO_WINDOW).stdout
        return f'"{pid}"' in out
    try:
        os.kill(pid, 0)
        return True
    except OSError:
        return False


def port_open(port):
    import socket
    s = socket.socket()
    s.settimeout(0.3)
    try:
        s.connect(("127.0.0.1", port))
        return True
    except OSError:
        return False
    finally:
        s.close()


def log(*a):
    print(*a, flush=True)
    sys.stdout.flush()
