"""Serves the two built sites on two local ports, the way a static host would.

    python website/dev/serve.py --build       build a local preview, then serve it
    python website/dev/serve.py               serve the preview build if there is one, else website/dist

  qubiqoin.com  ->  http://127.0.0.1:8801
  qubiqoin.org  ->  http://127.0.0.1:8802

--build runs website/build.py into website/dev/dist with the API at http://127.0.0.1:8787 (the mock
API, website/dev/mock_api.py) and with the links between the two sites pointing at these two ports.
Without the mock API running, the pages show their pre-launch state: that is the "prelaunch" scenario.

Clean URLs (/mining/ serves mining/index.html), 404.html with status 404 for unknown paths, and
no caching. Python standard library only.
"""
import argparse
import mimetypes
import pathlib
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import unquote, urlparse

DEV = pathlib.Path(__file__).resolve().parent
WEBSITE = DEV.parent
PREVIEW = DEV / "dist"
API = "http://127.0.0.1:8787"
PORTS = {"com": 8801, "org": 8802}

TYPES = {".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".mjs": "text/javascript; charset=utf-8",
         ".css": "text/css; charset=utf-8", ".json": "application/json", ".svg": "image/svg+xml", ".png": "image/png",
         ".ico": "image/x-icon", ".woff2": "font/woff2", ".txt": "text/plain; charset=utf-8", ".xml": "application/xml",
         ".webmanifest": "application/manifest+json", ".zip": "application/zip", ".webp": "image/webp"}


def build_preview(out=PREVIEW, ports=PORTS, api=API, extra=()):
    # the mock API stands in for the project's seed, so the live DNA Map draws its hub where the real seed is
    seed = [] if "--seed-geo" in extra else ["--seed-geo", "DE:51:9"]
    cmd = [sys.executable, str(WEBSITE / "build.py"), "--api", api, "--out", str(out),
           "--com-url", f"http://127.0.0.1:{ports['com']}", "--org-url", f"http://127.0.0.1:{ports['org']}", *seed, *extra]
    subprocess.run(cmd, check=True)


def handler_for(root):
    root = pathlib.Path(root).resolve()

    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def resolve(self):
            rel = unquote(urlparse(self.path).path).lstrip("/")
            target = (root / rel).resolve()
            if root != target and root not in target.parents:
                return None
            if target.is_dir():
                target = target / "index.html"
            return target if target.is_file() else None

        def do_GET(self):
            target, status = self.resolve(), 200
            if target is None:
                target, status = root / "404.html", 404
            data = target.read_bytes() if target.is_file() else b"Not found"
            ctype = TYPES.get(target.suffix.lower()) or mimetypes.guess_type(target.name)[0] or "application/octet-stream"
            self.send_response(status)
            self.send_header("Content-Type", ctype if target.is_file() else "text/plain")
            self.send_header("Content-Length", str(len(data)))
            self.send_header("Cache-Control", "no-store")
            self.send_header("X-Content-Type-Options", "nosniff")
            self.end_headers()
            if self.command != "HEAD":
                self.wfile.write(data)

        do_HEAD = do_GET

        def log_message(self, fmt, *args):
            pass

    return Handler


class QuietServer(ThreadingHTTPServer):
    """A browser that closes a connection early is not an error worth a traceback."""
    daemon_threads = True

    def handle_error(self, request, client_address):
        if isinstance(sys.exc_info()[1], (ConnectionError, TimeoutError)):
            return
        super().handle_error(request, client_address)


def start(root, port, host="127.0.0.1"):
    """Serve `root` on a background thread. Returns the server (call .shutdown() to stop)."""
    server = QuietServer((host, port), handler_for(root))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def main(argv=None):
    ap = argparse.ArgumentParser(description="Serve dist/com and dist/org on two local ports.")
    ap.add_argument("--build", action="store_true", help="build a local preview into website/dev/dist first")
    ap.add_argument("--dist", default=None, help="directory holding com/ and org/ (default: the preview build, else website/dist)")
    ap.add_argument("--com-port", type=int, default=PORTS["com"])
    ap.add_argument("--org-port", type=int, default=PORTS["org"])
    args = ap.parse_args(argv)
    ports = {"com": args.com_port, "org": args.org_port}
    if args.build:
        build_preview(ports=ports)
    dist = pathlib.Path(args.dist) if args.dist else (PREVIEW if (PREVIEW / "com").is_dir() else WEBSITE / "dist")
    if not (dist / "com").is_dir() or not (dist / "org").is_dir():
        raise SystemExit(f"serve: {dist} has no com/ and org/. Run with --build, or python website/build.py first.")
    servers = [start(dist / site, ports[site]) for site in ("com", "org")]
    print(f"serving {dist}")
    print(f"  qubiqoin.com -> http://127.0.0.1:{ports['com']}/")
    print(f"  qubiqoin.org -> http://127.0.0.1:{ports['org']}/")
    if dist == WEBSITE / "dist":
        print("  note: this is the production build: links between the sites go to the real domains and the API is the real one.")
    print("Ctrl+C to stop.", flush=True)
    try:
        threading.Event().wait()
    except KeyboardInterrupt:
        for s in servers:
            s.shutdown()


if __name__ == "__main__":
    main()
