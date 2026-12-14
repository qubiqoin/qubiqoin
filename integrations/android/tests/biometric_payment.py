"""Disposable host for BiometricPaymentDeviceTest. No device reset or credential entry."""
import argparse
import contextlib
import json
import os
from pathlib import Path
import queue
import re
import secrets
import socket
import subprocess as sp
import tempfile
import threading
import time
import urllib.request

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
BIN = Path(os.environ.get("QUBIQOIN_WALLET_TEST_BIN_DIR", ROOT / "target" / "release"))
APKS = ROOT / "integrations/android/app/build/outputs/apk"
TEST = "org.qubiqoin.mobile.BiometricPaymentDeviceTest#fingerprintApprovesOnePayment"
RUNNER = "org.qubiqoin.mobile.dev.test/androidx.test.runner.AndroidJUnitRunner"
FLAGS = getattr(sp, "CREATE_NO_WINDOW", 0)
TEST_ADDRESS = "dqbq1qf4x56n2df4x56n2df4x56n2df4x56n2df4x56n2df4x56n2df4xs6x2exk"


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def command(child, line):
    child.stdin.write(line + "\n")
    child.stdin.flush()


@contextlib.contextmanager
def background(binary, *args):
    with sp.Popen([BIN / (binary + ".exe"), *args], stdin=sp.PIPE, text=True,
                  stdout=sp.DEVNULL, stderr=sp.DEVNULL, creationflags=FLAGS) as proc:
        try:
            yield proc
        finally:
            if proc.poll() is None:
                try:
                    command(proc, "stop")
                    proc.wait(timeout=15)
                except (OSError, sp.TimeoutExpired):
                    proc.kill()
                    proc.wait(timeout=5)


def until(test, seconds, description):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            if test():
                return
        except OSError:
            pass
        time.sleep(0.2)
    raise RuntimeError("Timeout waiting for " + description)


class PrivateDevnet:
    def __init__(self, resources):
        self.resources = resources
        self.port = free_port()
        p2p = free_port()
        require(self.port != p2p, "Port conflict")
        self.url = f"http://127.0.0.1:{self.port}"
        self.http = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        data = resources.enter_context(tempfile.TemporaryDirectory(prefix="qbq-devnet-"))
        self.node = resources.enter_context(background(
            "qubiqoind", "--network", "devnet", "--no-seeds", "--allow-private-peers",
            "--listen", f"127.0.0.1:{p2p}", "--rpc", f"127.0.0.1:{self.port}",
            "--mode", "full", "--data-dir", data, "--stdin-control", "--log-level", "warn"))
        until(lambda: self.info()["height"] == 0, 35, "empty private devnet")
        print("Private devnet ready", flush=True)

    def get(self, path):
        require(self.node.poll() is None, "The private devnet stopped unexpectedly")
        with self.http.open(self.url + "/v1/" + path, timeout=3) as res:
            return json.load(res)

    def info(self):
        value = self.get("info")
        require(value["network"] == "devnet" and value["peers"] == 0, "Expected peerless devnet")
        return value

    def fund(self, address):
        require(re.fullmatch(r"dqbq1[a-z0-9]{59}", address), "Invalid devnet address")
        self.info()
        self.miner = self.resources.enter_context(background(
            "qubiqoin-miner", "--node", self.url, "--address", address,
            "--backend", "cpu", "--threads", "2", "--stdin-control", "--json"))
        def funded():
            require(self.miner.poll() is None, "The private miner stopped")
            return self.info()["height"] >= 8
        until(funded, 120, "disposable block rewards")
        command(self.miner, "pause")
        time.sleep(0.5)
        print("Mature private devnet funding at height", self.info()["height"], flush=True)

    def empty(self):
        require(self.get("mempool")["count"] == 0, "Unexpected transaction in private mempool")

    def confirm(self, txid):
        require(re.fullmatch("[a-f0-9]{64}", txid), "Invalid submitted txid")
        pool = self.get("mempool")
        require(pool["count"] == 1 and pool["txs"][0]["txid"] == txid, "Expected one reviewed payment")
        payment = pool["txs"][0]
        require(payment["size"] == 37_244 and payment["fee"] == 38, "Unexpected Economy size or fee")
        print("Node verified 37,244 bytes and a 38-qubit fee", flush=True)
        command(self.miner, "resume")
        until(lambda: self.get("mempool")["count"] == 0, 60, "private payment confirmation")
        command(self.miner, "pause")
        tx = self.get("tx/" + txid)
        require(tx["status"] == "confirmed" and tx["confirmations"] > 0, "Missing transaction inclusion")
        print("Node confirmed the single authorized payment", flush=True)


def run_device(net, options):
    require(re.fullmatch(r"emulator-[0-9]+", options.serial), "Emulator serial required")
    prefix = [str(Path(os.environ["ANDROID_HOME"]) / "platform-tools/adb.exe"), "-s", options.serial]

    def adb(*args):
        return sp.run([*prefix, *args], text=True, capture_output=True, check=True,
                      timeout=75, creationflags=FLAGS).stdout.strip()

    require(adb("shell", "getprop", "ro.kernel.qemu") == "1", "Only a disposable emulator is supported")
    if options.install:
        for apk in ["debug/app-debug.apk", "androidTest/debug/app-debug-androidTest.apk"]:
            require((APKS / apk).is_file(), "Build the debug and test APKs first")
            require("Success" in adb("install", "-r", "-t", str(APKS / apk)), "Debug installation failed")
    spec = f"tcp:{net.port}"
    adb("reverse", "--no-rebind", spec, spec)
    net.resources.callback(adb, "reverse", "--remove", spec)
    nonce = secrets.token_hex(16)
    proc = sp.Popen([*prefix, "shell", "am", "instrument", "-w", "-r",
                     "-e", "class", TEST, "-e", "qbqPort", str(net.port),
                     "-e", "qbqRun", nonce, RUNNER], stdout=sp.PIPE,
                    stderr=sp.STDOUT, text=True, encoding="utf-8", errors="replace", creationflags=FLAGS)
    lines = queue.Queue()
    def read():
        for line in proc.stdout:
            lines.put(line.strip())
        lines.put(None)
    threading.Thread(target=read, daemon=True).start()
    stages = ["FUND", "ENROLL", "UNLOCK", "CANCELLED", "PAYMENT", "MINE", "CONFIRMED"]
    passed = False
    try:
        while True:
            line = lines.get(timeout=190)
            if line is None:
                break
            match = re.fullmatch(r"INSTRUMENTATION_STATUS: qbqStep=" + nonce + r":([A-Z]+)(?::([a-z0-9]+))?", line)
            if not match:
                if "OK (1 test)" in line:
                    passed = True
                # Never print a UI tree, raw bundles, credentials or wallet snapshots.
                if "INSTRUMENTATION_STATUS: stack=" in line or "BiometricPaymentDeviceTest.kt:" in line:
                    print(line[:180], flush=True)
                continue
            stage, value = match.groups()
            require(stages and stage == stages.pop(0), "Unexpected biometric test stage")
            print(stage, flush=True)
            if stage == "FUND":
                net.fund(value)
            elif stage in ("ENROLL", "UNLOCK", "PAYMENT"):
                net.empty()
                # A real system prompt is created first by the application.
                time.sleep(1.2)
                require(proc.poll() is None, "Instrumentation closed during a biometric prompt")
                result = adb("emu", "finger", "touch", str(options.finger_id))
                require("OK" in result, "Fingerprint event was not accepted")
            elif stage == "MINE":
                net.confirm(value)
            else:
                net.empty()
        require(proc.wait(timeout=5) == 0 and passed and not stages, "Failed or incomplete instrumentation")
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=5)
        proc.stdout.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--serial")
    parser.add_argument("--finger-id", type=int, default=1)
    parser.add_argument("--host-only", action="store_true")
    parser.add_argument("--install", action="store_true")
    opts = parser.parse_args()
    with contextlib.ExitStack() as cleanup:
        private = PrivateDevnet(cleanup)
        if opts.host_only:
            private.fund(TEST_ADDRESS)
            private.empty()
        else:
            run_device(private, opts)
    print("Host fixture passed" if opts.host_only else "Biometric payment passed", flush=True)
