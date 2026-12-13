"""Exercise the actual API handlers on loopback with no TLS files, funds or external requests."""
import http.client
import json
import os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import socket
import subprocess
import tempfile
import threading
import time

CADDY = os.environ.get("CADDY", "caddy")
SOURCE = Path(__file__).with_name("Caddyfile")


class Node(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        self.server.requests.append((self.command, self.path, dict(self.headers), b""))
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Access-Control-Allow-Origin", "*")
        self.end_headers()
        self.wfile.write(b"{}")

    def do_POST(self):
        data = self.rfile.read(int(self.headers["Content-Length"]))
        self.server.requests.append((self.command, self.path, dict(self.headers), data))
        if len(data) != int(self.headers["Content-Length"]):
            return
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(json.dumps({"txid": "a" * 64}).encode())


def test(port, upstream):
    def request(method, path, headers=None, body=None):
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=4)
        try:
            conn.request(method, path, body=body, headers=headers or {})
            response = conn.getresponse()
            return response.status, response.headers, response.read()
        finally:
            conn.close()

    for _ in range(60):
        try:
            result = request("GET", "/v1/info", {"Origin": "https://qubiqoin.org"})
            break
        except ConnectionRefusedError:
            time.sleep(0.05)
    else:
        raise AssertionError("Caddy failed to start on loopback")
    assert result[0] == 200 and result[1]["Access-Control-Allow-Origin"] == "https://qubiqoin.org"
    assert "Access-Control-Allow-Origin" not in request("GET", "/v1/info", {"Origin": "https://example.com"})[1]
    headers = {"Content-Type": "application/json", "Origin": "chrome-extension://" + "a" * 32,
               "X-QBQ-Wallet": "chrome-v1", "X-Real-IP": "192.0.2.1"}
    small = b'{"hex":"00"}'
    assert "POST" not in request("OPTIONS", "/v1/tx", {"Origin": "https://qubiqoin.com"})[1].get(
        "Access-Control-Allow-Methods", "")
    upstream.requests.clear()
    for path in ("/rpc", "/v1/tx/", "/v1/tx?foo=1", "/v1/mining/template", "/v1/names/market", "/v1/info"):
        assert request("POST", path, headers, small)[0] == 405, path
    for invalid in ({"Content-Type": "text/plain"}, {"X-QBQ-Wallet": "other"}, {"Origin": "https://qubiqoin.com"},
                    {"Origin": "null"}, {"Origin": "chrome-extension://" + "z" * 32}):
        assert request("POST", "/v1/tx", headers | invalid, small)[0] == 405, invalid
    for missing in ("Origin", "X-QBQ-Wallet"):
        assert request("POST", "/v1/tx", {k: v for k, v in headers.items() if k != missing}, small)[0] == 405
    assert not upstream.requests
    body = json.dumps({"hex": "00" * 298000}).encode()
    result = request("POST", "/v1/tx", headers, body)
    assert result[0] == 200 and result[1]["Cache-Control"] == "no-store", result
    assert len(upstream.requests) == 1
    method, path, sent, data = upstream.requests[0]
    assert method == "POST" and path == "/v1/tx" and data == body
    assert "Origin" not in sent and "X-Qbq-Wallet" not in sent and sent["X-Real-Ip"] == "127.0.0.1", sent
    assert "Access-Control-Allow-Origin" not in result[1]
    try:
        status = request("POST", "/v1/tx", headers, b"0" * (600 * 1024 + 1))[0]
        assert status >= 400, status
    except (ConnectionResetError, BrokenPipeError):
        pass
    assert all(len(item[-1]) <= 600 * 1024 for item in upstream.requests)
    print("Chrome relay routing, request limits, CORS, client address and method checks passed.")


def main():
    with ThreadingHTTPServer(("127.0.0.1", 0), Node) as upstream, tempfile.TemporaryDirectory() as tmp:
        upstream.requests = []
        with socket.socket() as reserve:
            reserve.bind(("127.0.0.1", 0))
            port = reserve.getsockname()[1]
        text = SOURCE.read_text(encoding="utf-8")
        rules = text[text.index("(security_headers) {"):text.index("(static_site) {")]
        rules += text[text.index("(api_cors) {"):text.index("# --------------------------------------------------------- update mirror")]
        rules = rules.replace("https://api.qubiqoin.com {", f"http://127.0.0.1:{port} {{")
        rules = rules.replace("import cloudflare_tls", "").replace("127.0.0.1:40334", f"127.0.0.1:{upstream.server_port}")
        config = Path(tmp) / "Caddyfile"
        config.write_text("{\n admin off\n auto_https off\n}\n" + rules, encoding="utf-8")
        args = ["--config", str(config), "--adapter", "caddyfile"]
        env = os.environ | {"APPDATA": tmp, "XDG_CONFIG_HOME": tmp, "XDG_DATA_HOME": tmp}
        subprocess.run([CADDY, "validate", *args], env=env, check=True)
        process = subprocess.Popen([CADDY, "run", *args], env=env)
        thread = threading.Thread(target=upstream.serve_forever, daemon=True)
        thread.start()
        try:
            test(port, upstream)
        finally:
            process.terminate()
            process.wait(timeout=5)
            upstream.shutdown()
            thread.join()


if __name__ == "__main__":
    main()
