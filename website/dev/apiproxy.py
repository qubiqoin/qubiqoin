"""A read-only pass-through to a real node API, for previewing a local build against real data.

    python website/dev/apiproxy.py                          https://api.qubiqoin.com on 127.0.0.1:8787

The public API answers only the sites' own origins (Access-Control-Allow-Origin names qubiqoin.com
and qubiqoin.org), so a build served from 127.0.0.1 cannot read it directly. This forwards GET and
HEAD requests for /v1/... to the upstream unchanged (with If-None-Match, so an unchanged answer is
a 304 without a body), returns its status, body, Content-Type, Cache-Control and ETag, and adds
"Access-Control-Allow-Origin: *". Nothing else: no POST, no other path, no caching of its own, no
header of the browser beyond Accept and If-None-Match. The data the pages show is exactly what the
upstream sent. Python standard library only.
"""
import argparse
import sys
import threading
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

UPSTREAM = "https://api.qubiqoin.com"
PORT = 8787


def handler_for(upstream):
    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def answer(self, status, body, headers):
            self.send_response(status)
            for k, v in headers:
                self.send_header(k, v)
            self.send_header("Access-Control-Allow-Origin", "*")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            if self.command != "HEAD":
                self.wfile.write(body)

        def do_GET(self):
            if not self.path.startswith("/v1/") or len(self.path) > 600:
                return self.answer(404, b'{"error":{"code":"not_found","message":"the proxy forwards /v1/ only"}}', [("Content-Type", "application/json")])
            req = urllib.request.Request(upstream + self.path, headers={"Accept": "application/json", "User-Agent": "qubiqoin-website-preview"})
            if self.headers.get("If-None-Match"):
                req.add_header("If-None-Match", self.headers["If-None-Match"])
            try:
                with urllib.request.urlopen(req, timeout=10) as r:
                    status, body, h = r.status, r.read(), r.headers
            except urllib.error.HTTPError as e:
                status, body, h = e.code, e.read(), e.headers
            except (urllib.error.URLError, TimeoutError, OSError):
                return self.answer(502, b'{"error":{"code":"unavailable","message":"the upstream did not answer"}}', [("Content-Type", "application/json")])
            keep = [(k, h[k]) for k in ("Content-Type", "Cache-Control", "ETag", "Retry-After") if h.get(k)]
            self.answer(status, body, keep)

        do_HEAD = do_GET

        def log_message(self, fmt, *args):
            pass

    return Handler


class QuietServer(ThreadingHTTPServer):
    daemon_threads = True

    def handle_error(self, request, client_address):
        if isinstance(sys.exc_info()[1], (ConnectionError, TimeoutError)):
            return
        super().handle_error(request, client_address)


def start(upstream=UPSTREAM, port=PORT, host="127.0.0.1"):
    """Serve on a background thread. Returns the server (call .shutdown() to stop)."""
    server = QuietServer((host, port), handler_for(upstream.rstrip("/")))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def main(argv=None):
    ap = argparse.ArgumentParser(description="Read-only pass-through to a real node API for a local preview.")
    ap.add_argument("--upstream", default=UPSTREAM)
    ap.add_argument("--port", type=int, default=PORT)
    args = ap.parse_args(argv)
    start(args.upstream, args.port)
    print(f"forwarding GET http://127.0.0.1:{args.port}/v1/... -> {args.upstream}/v1/...  (Ctrl+C to stop)", flush=True)
    try:
        threading.Event().wait()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
