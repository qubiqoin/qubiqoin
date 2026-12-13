"""Check static, Talks, API and update response headers through loopback Caddy.

No deployment files, TLS certificates or external services are used. A local
stand-in supplies the upstream cache rules for representative responses.
"""
from contextlib import contextmanager
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import socket
import subprocess
import re
import tempfile
import threading
import time

CADDY = os.environ.get("CADDY", "caddy")
SOURCE = Path(__file__).with_name("Caddyfile")


class Upstream(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        self.send_response(403 if self.path.endswith("/private") else 200)
        self.send_header("Content-Type", "application/json")
        # Deliberately return a cacheable default for the Talks root.
        cacheable = self.path in ("/v1/info", "/api/talks/")
        self.send_header("Cache-Control", "public, max-age=5" if cacheable else "no-store")
        if self.path.startswith("/api/talks/"):
            self.send_header("Cross-Origin-Resource-Policy", "same-origin")
        self.end_headers()
        self.wfile.write(b"{}")


def get(port, path):
    conn = HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        conn.request("GET", path)
        response = conn.getresponse()
        body = response.read()
        return response.status, response.headers, body
    finally:
        conn.close()


@contextmanager
def local_origin(root, backend):
    sites = ("qubiqoin.com", "qubiqoin.org", "www.qubiqoin.com", "www.qubiqoin.org",
             "api.qubiqoin.com", "updates.qubiqoin.org")
    config = SOURCE.read_text(encoding="utf-8").replace("import cloudflare_tls", "")
    assert set(re.findall(r"^https://([^ ]+) \{", config, re.MULTILINE)) == set(sites)
    ports = {}
    reservations = []
    for site in sites:
        sock = socket.socket()
        reservations.append(sock)
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
        ports[site] = port
        config = config.replace("https://" + site + " {", f"http://127.0.0.1:{port} {{\n\tbind 127.0.0.1")
    for value in ("com", "org"):
        config = config.replace(f"/var/www/qubiqoin/{value}", '"' + root.as_posix() + '"')
    config = config.replace("/var/www/qubiqoin-updates", '"' + root.as_posix() + '"')
    for old in (40334, 40921):
        config = config.replace(f"127.0.0.1:{old}", f"127.0.0.1:{backend}")
    conf = root / "Caddyfile"
    conf.write_text(config, encoding="utf-8")
    args = ["--config", str(conf), "--adapter", "caddyfile"]
    env = os.environ | {"APPDATA": str(root), "XDG_CONFIG_HOME": str(root), "XDG_DATA_HOME": str(root)}
    for sock in reservations:
        sock.close()
    subprocess.run([CADDY, "validate", *args], check=True, env=env)
    process = subprocess.Popen([CADDY, "run", *args], env=env)
    try:
        for _ in range(100):
            if process.poll() is not None:
                raise RuntimeError("Caddy could not start")
            try:
                get(ports[sites[0]], "/")
                break
            except ConnectionRefusedError:
                time.sleep(0.05)
        else:
            raise AssertionError("Caddy did not answer on loopback")
        yield ports
    finally:
        process.terminate()
        process.wait(timeout=5)


def check(port, path, expected_status, expected_cache):
    status, headers, body = get(port, path)
    assert status == expected_status, (path, status)
    if expected_cache is not None:
        assert headers.get_all("Cache-Control") == [expected_cache], (path, headers.get_all("Cache-Control"))
    for name, value in (
        ("X-Content-Type-Options", "nosniff"),
        ("Strict-Transport-Security", "max-age=31536000"),
        ("X-Frame-Options", "DENY"),
        ("Referrer-Policy", "no-referrer"),
        ("Cross-Origin-Opener-Policy", "same-origin"),
    ):
        assert headers.get(name) == value, (path, name)
    assert not headers.get("Server"), path
    csp = headers.get("Content-Security-Policy", "")
    for directive in ("default-src 'self'", "script-src 'self'", "base-uri 'none'", "frame-ancestors 'none'"):
        assert directive in csp.split("; "), (path, directive)
    assert "camera=()" in headers.get("Permissions-Policy", ""), path
    if path.startswith("/api/talks/") or path.startswith("/v1/"):
        assert headers.get_content_type() == "application/json", path
        assert isinstance(json.loads(body), dict), path
    elif status == 404 and path.startswith("/missing"):
        assert body == b"local fixture", path
    return headers


def run():
    with ThreadingHTTPServer(("127.0.0.1", 0), Upstream) as backend, tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        for name in ("index.html", "404.html", "config.js", "asset.css", "mainnet/latest.manifest", "mainnet/1.2.0/file.zip"):
            path = root / name
            path.parent.mkdir(exist_ok=True, parents=True)
            path.write_text("local fixture", encoding="ascii")
        thread = threading.Thread(target=backend.serve_forever, daemon=True)
        thread.start()
        try:
            with local_origin(root, backend.server_port) as ports:
                immutable = "public, max-age=31536000, immutable"
                for domain in ("qubiqoin.com", "qubiqoin.org"):
                    site = ports[domain]
                    check(site, "/", 200, "public, max-age=300")
                    check(site, "/asset.css?v=123", 200, immutable)
                    check(site, "/config.js?v=123", 200, "public, max-age=300")
                    for path in ("/missing.js?v=123", "/missing/", "/missing"):
                        check(site, path, 404, "no-store")
                    redirect = check(ports["www." + domain], "/docs/", 301, None)
                    assert redirect.get("Location") == f"https://{domain}/docs/"

                talks = ports["qubiqoin.com"]
                for path in ("/api/talks/session", "/api/talks/", "/api/talks/messages.js?v=123"):
                    check(talks, path, 200, "no-store")
                check(talks, "/api/talks/private", 403, "no-store")
                api = ports["api.qubiqoin.com"]
                check(api, "/v1/info", 200, "public, max-age=5")
                for path in ("/v1/mempool", "/v1/health", "/v1/utxo/example/0"):
                    check(api, path, 200, "no-store")
                check(api, "/other", 404, "no-store")
                mirror = ports["updates.qubiqoin.org"]
                check(mirror, "/mainnet/latest.manifest", 200, "public, max-age=60")
                check(mirror, "/mainnet/1.2.0/file.zip", 200, immutable)
                check(mirror, "/mainnet/1.2.0/missing.zip", 404, "no-store")
                check(mirror, "/other", 404, "no-store")

                # Force the local reverse proxy's own error handlers to run.
                backend.shutdown()
                backend.server_close()
                check(talks, "/api/talks/session", 502, "no-store")
                check(api, "/v1/health", 503, "no-store")
                print("Security headers and cache policy passed for both sites, redirects, Talks, API and mirror.")
        finally:
            backend.shutdown()
            thread.join()


if __name__ == "__main__":
    run()
