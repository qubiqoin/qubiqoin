"""Builds the two static QUBIQOIN sites from one source tree. Python standard library only.

    python website/build.py                                  production build
    python website/build.py --api http://127.0.0.1:8787      local preview against the mock API
    python website/build.py --launched                       after the network has launched

Output: website/dist/com (https://qubiqoin.com) and website/dist/org (https://qubiqoin.org).
Clean URLs: /mining/ is written as mining/index.html.

What it does
  * renders every page of pages.PAGES into the shared layout (templates/base.html), with
    the shared header and footer, so navigation is the same on both domains;
  * copies design/assets (read-only input) into each site as /assets and website/shared as
    /s, and adds a content hash to every reference for cache busting;
  * writes config.js (API base URL, launch state), sitemap.xml, robots.txt, llms.txt,
    llms-full.txt, .well-known/security.txt, site.webmanifest, favicon.ico, the icon sprite
    /s/icons.svg and, when a key is given, the IndexNow key file;
  * renders the documentation portal (docsmap.py, docsite.py): hand-written Markdown under
    website/docs, the consensus specification and the API contract rendered from docs/spec,
    diagrams drawn at build time, and the static search index /docs/search-index.json;
  * lists downloads ONLY from a release manifest. Without one the download page says that no
    release has been published and shows no file, no checksum and no version.

Options
  --api URL               base URL of the DNA (node) REST API the pages call. Default https://api.qubiqoin.com
  --out DIR               output directory. Default website/dist
  --launched              the network has launched: an unreachable API then reads "Network data
                          unavailable" instead of "Pre-launch", and launch-dependent text changes
  --com-url / --org-url   where links between the two sites point (local preview). Canonical
                          URLs, sitemaps and JSON-LD always use the real domains.
  --indexnow KEY          write /KEY.txt on both sites (IndexNow ownership file). None by default.
  --seed-geo CC:LAT:LON   the country of the DNA behind --api, at the centre of that country, where the live
                          DNA Map joins its lines. Default: the project's seed (DE:51:9) for the default API,
                          none for any other API.
  --release-manifest FILE the release manifest (see below). Default: website/data/release/qubiqoin-mainnet.manifest
                          when that file exists.
  --release-sig FILE      its detached signature. Default: the manifest's path plus ".sig".
  --release-key FILE      the release public key. Default: release-keys/production.pub at the repository root.
  --allow-unverified-manifest
                          PREVIEW ONLY: list a manifest without checking its signature, on any network. The
                          download page then carries a visible notice that it is an unverified preview.
  --write-spec-js         rewrite website/shared/spec.js (consensus constants for the scripts) from the
                          specification. Without it the build stops when that file is out of date.

Release manifest
  The canonical binary manifest of docs/spec/releases-and-upgrades.md, written by
  `qubiqoin-release manifest` and signed by `qubiqoin-release sign`. The build
    1. runs `qubiqoin-release verify` with the release public key (both ML-DSA-87 and
       SLH-DSA-SHAKE-256s must verify) BEFORE it reads a single field;
    2. parses the manifest strictly (release.py) and requires it to be for mainnet;
    3. lists each file with its size, SHA-256 and SHA3-256, and builds every download address
       from the signed version and the signed file name.
  The build stops if the tool has not been built, the key or the signature is missing, the
  signature does not verify or the manifest breaks a rule. It never lists an unverified file.
  macOS and iOS can not appear: the manifest format has no such platform.
"""
import argparse
import datetime
import hashlib
import html
import json
import pathlib
import re
import shutil
import sys

ROOT = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT.parent / "tools" / "design"))

import build_brand_kit  # noqa: E402
import bloch         # noqa: E402
import orbit         # noqa: E402
import medallion     # noqa: E402
import section_art   # noqa: E402
import diagrams      # noqa: E402
import docsite       # noqa: E402
import faq as F      # noqa: E402
import htmltext      # noqa: E402
import gallery       # noqa: E402
import icons         # noqa: E402
import md            # noqa: E402
import pages as P    # noqa: E402
import release as R  # noqa: E402
import seo           # noqa: E402
import walletpage    # noqa: E402
from icons import ic, os_logo  # noqa: E402

REPO_ROOT = ROOT.parent
DESIGN = REPO_ROOT / "design" / "assets"
BRAND_KIT = "qubiqoin-brand-kit.zip"
API_MD = REPO_ROOT / "docs" / "spec" / "api.md"
DEFAULT_API = "https://api.qubiqoin.com"
DEFAULT_MANIFEST = ROOT / "data" / "release" / "qubiqoin-mainnet.manifest"
DEFAULT_RELEASE_KEY = REPO_ROOT / "release-keys" / "production.pub"

# Files of the design system this build cannot work without.
DESIGN_REQUIRED = ["tokens.css", "fx.css", "fx.js", "theme-init.js", "loader/qbq-loader.css", "loader/qbq-loader.js",
                   "loader/loader.html", "brand/qubiqoin-lockup-horizontal-light.svg", "brand/qubiqoin-lockup-horizontal-dark.svg",
                   "brand/qubiqoin-mark-blue.svg", "icons/favicon.ico", "icons/favicon.svg", "icons/favicon-16.png",
                   "icons/favicon-32.png", "icons/favicon-48.png", "icons/apple-touch-icon.png",
                   "icons/icon-192.png", "icons/icon-512.png", "icons/icon-maskable-512.png", "icons/og-image.png"]

NO_RELEASE_NOTE = ('<p><b>Today none of this can be downloaded.</b> No release has been signed, so this page offers no file for any platform. The Linux packages and the container image are still being built and checked; their page says what exists: <a href="/docs/install/linux-packages-and-docker/">Linux packages and Docker</a>. The DNA software, the miner, the command-line wallet and the wallet daemon can be built from the source code: <a href="/docs/developers/build-and-test/">building from source</a>.</p>')

PLATFORMS = R.OS_NAMES
SOON = [("Desktop wallet for Linux", "Planned"), ("macOS", "Planned"), ("iOS", "Coming soon")]

def fail(message):
    raise SystemExit("build: " + message)


# The seed DNA behind the default API (api.qubiqoin.com in front of seed1.qubiqoin.com): its country,
# at the centre of that country in whole degrees, the same kind of point as the counts of /v1/netmap.
# The live DNA Map joins every country to it. Another API is another observer, somewhere else: then
# no hub is drawn unless --seed-geo names one.
DEFAULT_SEED = {"country": "DE", "lat": 51, "lon": 9}


def seed_geo(args, api):
    if args.seed_geo:
        m = re.fullmatch(r"([A-Z]{2}):(-?\d{1,2}):(-?\d{1,3})", args.seed_geo)
        if not m or not (-90 <= int(m.group(2)) <= 90 and -180 <= int(m.group(3)) <= 180):
            fail("--seed-geo is CC:LAT:LON, a country code and the centre of that country in whole degrees, for example DE:51:9")
        return {"country": m.group(1), "lat": int(m.group(2)), "lon": int(m.group(3))}
    return dict(DEFAULT_SEED) if api == DEFAULT_API else None


# ------------------------------------------------------------------ design inputs

def check_design():
    missing = [f for f in DESIGN_REQUIRED if not (DESIGN / f).is_file()]
    if missing:
        fail("the design system is not complete yet, missing: " + ", ".join(missing))


def design_colors():
    return {"background": "#0b0b0d", "theme": "#0b0b0d"}


def loader_markup():
    """The website overlay block, taken from design/assets/loader/loader.html as documented
    there (first element of <body>). It never blocks content: the design's script removes it
    at DOMContentLoaded or after its hard timeout, and without script it is never shown."""
    text = (DESIGN / "loader" / "loader.html").read_text(encoding="utf-8")
    m = re.search(r'<div class="qbq-loader" data-qbq-loader="overlay".*?\n</div>', text, re.S)
    if not m:
        fail("design/assets/loader/loader.html has no data-qbq-loader=\"overlay\" block")
    return m.group(0)


# ------------------------------------------------------------------ release manifest

def load_manifest(args):
    """The verified release, or None when no manifest exists. See the module docstring."""
    path = pathlib.Path(args.release_manifest) if args.release_manifest else (DEFAULT_MANIFEST if DEFAULT_MANIFEST.is_file() else None)
    if path is None:
        return None
    if not path.is_file():
        fail(f"release manifest not found: {path}")
    key = pathlib.Path(args.release_key) if args.release_key else DEFAULT_RELEASE_KEY
    verified, finger = False, None
    try:
        if not args.allow_unverified_manifest:
            tool = R.find_tool(REPO_ROOT)
            if tool is None:
                fail("a release manifest was given but the release tool is not built, so its signature cannot be checked. "
                     "Run: cargo build --release -p qubiqoin-release")
            if not key.is_file():
                fail(f"a release manifest was given but the release public key is missing: {key}")
            sig = pathlib.Path(args.release_sig) if args.release_sig else pathlib.Path(str(path) + ".sig")
            R.verify(tool, key, path, sig)          # nothing of the manifest is read before this
            verified = True
        if key.is_file():
            finger = R.fingerprint(key)
        m = R.parse(path.read_bytes())
    except R.ManifestError as e:
        fail(f"release manifest: {e}")
    if m["network"] != "mainnet" and not args.allow_unverified_manifest:
        fail(f"release manifest is for {m['network']}; the download page lists mainnet releases only")
    m["verified"] = verified
    m["fingerprint"] = finger
    return m


def size_text(n):
    for unit, d in (("GB", 1 << 30), ("MB", 1 << 20), ("kB", 1 << 10)):
        if n >= d:
            return f"{n / d:.1f} {unit}"
    return f"{n} bytes"


def downloads_html(release):
    e = html.escape
    soon = "".join(f'<li class="dl-soon"><span class="dl-os">{e(name)}</span><span class="pill">{e(state)}</span></li>' for name, state in SOON)
    if not release:
        rows = "".join(f'<li><span class="dl-os">{os_logo(key)}{e(name)}</span><span class="pill">Not published yet</span></li>' for key, name in PLATFORMS.items())
        return ('<div class="notice warn" role="status">' + ic("info") +
                '<div><b>No release has been published yet.</b> There is no file to download. When the first release is '
                'published, this page lists every file from the signed release manifest with its checksums.</div></div>'
                '<h2 class="t-h3">Platforms</h2>'
                f'<ul class="dl-platforms glass">{rows}{soon}</ul>')
    version = release["version"]
    out = []
    if not release["verified"]:
        out.append('<div class="notice bad" role="status">' + ic("warn") + '<div><b>Unverified preview. This is not a release.</b> This page was built '
                   'from a manifest whose signature was not checked, to preview the layout. Do not download anything from it.</div></div>')
    manifest, signature = R.manifest_urls(version, release["network"])
    out.append(f'<p class="t-lead dl-version">Version <b class="tnum">{e(version)}</b>, published {e(release["date"])}, '
               f'manifest valid until {e(release["expires_date"])}' + ("" if release["network"] == "mainnet" else f' for {e(release["network"])}')
               + f'. <a href="{e(R.notes_url(version))}" rel="noopener">Release notes on GitHub</a>.</p>')
    if release["mandatory"]:
        out.append('<div class="notice warn" role="note">' + ic("info") + '<div><b>This release is marked mandatory.</b> Older versions are expected to stop '
                   'working correctly with the network.</div></div>')
    for key, name in PLATFORMS.items():
        files = [a for a in release["assets"] if R.PLATFORMS[a["platform"]][0] == key]
        out.append(f'<section class="glass dl-card" aria-labelledby="dl-{key}"><h2 class="t-h3 dl-os-h" id="dl-{key}">{os_logo(key)}{e(name)}</h2>')
        if not files:
            out.append('<p class="muted">No file for this platform in this release.</p>')
        for a in files:
            label = R.PLATFORMS[a["platform"]][2]
            hid = f"sum-{a['platform']}"
            out.append(
                '<div class="dl-file">'
                f'<div class="dl-file-head"><div><b>{e(label)}</b><span class="mono dl-name">{e(a["name"])}</span>'
                f'<span class="muted">{e(size_text(a["length"]))} ({a["length"]:,} bytes)</span></div>'
                f'<a class="btn btn-primary" href="{e(R.asset_url(version, a["name"]))}" rel="noopener">{ic("download")}Download<span class="sr-only"> {e(label)}</span></a></div>'
                f'<div class="hashbox"><span class="t-caption">SHA-256</span><span class="hash" id="{hid}-a">{e(a["sha256"])}</span>'
                f'<button class="btn btn-sm" type="button" data-copy="#{hid}-a">{ic("copy")}<span data-copy-label>Copy</span></button></div>'
                f'<div class="hashbox"><span class="t-caption">SHA3-256</span><span class="hash" id="{hid}-b">{e(a["sha3_256"])}</span>'
                f'<button class="btn btn-sm" type="button" data-copy="#{hid}-b">{ic("copy")}<span data-copy-label>Copy</span></button></div>'
                '</div>')
        out.append("</section>")
    finger = (f'<div class="hashbox"><span class="t-caption">Release key fingerprint</span><span class="hash" id="relkey">{e(release["fingerprint"])}</span>'
              f'<button class="btn btn-sm" type="button" data-copy="#relkey">{ic("copy")}<span data-copy-label>Copy</span></button></div>'
              if release["fingerprint"] else "")
    out.append('<section class="glass dl-card"><h2 class="t-h3">The signed manifest</h2>'
               '<p>The list above is the release manifest, a small file signed with the project\'s release key. '
               'The signature is valid only if both ML-DSA-87 and SLH-DSA-SHAKE-256s verify.</p>'
               f'<p><a href="{e(manifest)}" rel="noopener">Manifest</a> and <a href="{e(signature)}" rel="noopener">its signature</a>, '
               f'sequence number {release["sequence"]:,}.</p>{finger}</section>')
    out.append(f'<section class="glass dl-card"><h2 class="t-h3">Not available yet</h2><ul class="dl-platforms">{soon}</ul></section>')
    return "\n".join(out)


# ------------------------------------------------------------------ shared page parts

class Build:
    def __init__(self, args):
        self.args = args
        self.launched = bool(args.launched)
        self.api = args.api.rstrip("/")
        if not re.fullmatch(r"https?://[A-Za-z0-9.-]+(:\d+)?(/[A-Za-z0-9._~/-]*)?", self.api):
            fail("--api must be an http(s) URL without query or fragment")
        self.api_origin = re.match(r"https?://[^/]+", self.api).group(0)
        self.seed = seed_geo(args, self.api)
        self.links = {"com": (args.com_url or P.SITES["com"]["url"]).rstrip("/"),
                      "org": (args.org_url or P.SITES["org"]["url"]).rstrip("/")}
        self.out = pathlib.Path(args.out).resolve() if args.out else ROOT / "dist"
        self.today = datetime.date.today()
        self.release = load_manifest(args)
        self.colors = design_colors()
        self.loader = loader_markup()
        self.faq = F.groups(self.launched)                               # plain: for JSON-LD
        self.faq_shown = F.groups(self.launched, both=not self.launched)   # with both launch states, for the page
        self.base = (ROOT / "templates" / "base.html").read_text(encoding="utf-8")
        self.versions = {}
        self.graph_version = ""
        self.docs = docsite.Docs(self)
        self.texts = {}             # (site, key) -> plain text of the page, for llms-full.txt

    def fail(self, message):
        fail(message)

    # ---- links and variables

    def site_base(self, site, target):
        """Prefix of a link from `site` to a page of `target`: empty on the same site."""
        return "" if site == target else self.links[target]

    def variables(self, site):
        com, org = self.site_base(site, "com"), self.site_base(site, "org")
        return {"com": com, "org": org, "repo": P.REPO, "upstream": P.UPSTREAM, "founder": P.FOUNDER, "api": self.api,
                "com_host": "qubiqoin.com", "org_host": "qubiqoin.org",
                "net_card": self.net_card(com), "steps": self.steps(com, org), "coin": self.coin(), "medallion": self._medallion, "compare": self.compare(),
                "search_card": self.search_card(com), "net_strip": self.net_strip(com), "pulse_card": self.pulse_card(com),
                "release_state": self.release_state(org),
                "economics": org + "/docs/mining/reward-economics/"}

    def coin(self):
        """The slot of the hero object, a Bloch sphere. The still picture (bloch.py, inline SVG
        coloured by the theme's tokens) is what shows without WebGL, with effects off, with
        reduced motion and on phones; coin3d.js replaces it by the canvas where 3D may run."""
        if not hasattr(self, "_coin"):
            mark = (DESIGN / "brand" / "qubiqoin-mark.svg").read_text(encoding="utf-8")
            paths = re.findall(r'<path d="([^"]+)"', mark)
            if len(paths) != 2:
                fail("design/assets/brand/qubiqoin-mark.svg: expected the two paths of the mark")
            self._medallion = medallion.draw(paths)
            self._coin = ('<div class="hero-coin" data-coin aria-hidden="true">' + orbit.illustration()
                          + '<div class="coin-static">' + bloch.svg(paths)
                          + '</div><canvas class="coin-canvas" hidden></canvas>'
                          + orbit.illustration(front=True) + '</div>')
        return self._coin

    def compare(self):
        """QUBIQOIN's design next to Bitcoin's, as facts. QUBIQOIN's numbers come from the
        consensus specification; Bitcoin's are its published consensus parameters."""
        c = self.docs.c
        n = lambda v: f"{v:,}"
        rows = [
            ("Signatures on a spend", "ECDSA or Schnorr on the secp256k1 elliptic curve: one family, not quantum-resistant",
             "ML-DSA-87 (FIPS 204) and SLH-DSA-SHAKE-256s (FIPS 205): two post-quantum families, both required"),
            ("Size of a single-signer authorization", "about 0.1 kB", f"{n(c['auth_bytes'])} bytes, about 37 kB"),
            ("Authorizations per block", "a few thousand", f"at most {c['max_auths_per_block']} ({c['payments_per_block']} ordinary payments measured)"),
            ("Block target", "600 seconds", f"{c['target_spacing']} seconds"),
            ("Block subsidy", "50 BTC at first, halved after each 210,000 blocks",
             f"5 QBQ at first, halving every {n(c['halving_interval'])} blocks"),
            ("Supply", "nominal cap 21,000,000 BTC", f"nominal cap 21,000,000 QBQ; the schedule issues {c['total_issuance_qbq']} QBQ"),
            ("Proof of work", "double SHA-256, mined with ASICs", "KryptoHash, memory-hard, mined on CPUs and GPUs"),
            ("Who is paid for a block", "the miner that finds the block takes subsidy and fees",
             "a reward pool kept by consensus, credited by shares and paid out by consensus rules"),
            ("Ledger", "public: amounts and addresses are visible", "public: amounts and addresses are visible"),
            ("Spending conditions", "Bitcoin Script", "QScript v1 policies: thresholds, timelocks, hash locks. No loops, no tokens"),
            ("Names", "not part of consensus", "Q-ID names, records in consensus"),
        ]
        body = "".join(f'<tr><th scope="row">{html.escape(a)}</th><td data-label="Bitcoin">{html.escape(b)}</td><td data-label="QUBIQOIN">{html.escape(q)}</td></tr>'
                       for a, b, q in rows)
        # the one row that depends on the launch state: it follows the API like every other statement of that kind
        state = ("launched recently; " if self.launched else
                 '<span class="when-pre">not launched yet; </span><span class="when-live">launched recently; </span>')
        body += ('<tr><th scope="row">Track record</th><td data-label="Bitcoin">running since 2009</td>'
                 f'<td data-label="QUBIQOIN">{state}internally reviewed, not independently audited</td></tr>')
        return ('<div class="table-wrap"><table class="data compare"><caption class="sr-only">QUBIQOIN compared with Bitcoin: design facts</caption>'
                '<thead><tr><th scope="col">Property</th><th scope="col">Bitcoin</th><th scope="col">QUBIQOIN</th></tr></thead>'
                f'<tbody>{body}</tbody></table></div>')

    # ---- components shared by both landing pages. This markup is what a visitor without
    # script sees, so it states only what is true without any data; site.js and home.js
    # replace it with the live state.

    def net_card(self, com):
        pill = "Unavailable" if self.launched else "Pre-launch"
        why = ("The DNA that serves this site did not answer." if self.launched
               else "The QUBIQOIN Network has not launched, so there is nothing to measure yet.")
        return (f'<section class="glass net-card" data-net-card data-state="unavailable" aria-label="QUBIQOIN Network status">'
                f'<div class="card-head"><h2 class="t-label">QUBIQOIN Network</h2><span class="pill" data-net-state>{pill}</span></div>'
                f'<div class="net-off"><b>Network data unavailable</b><span data-net-empty>{why}</span></div>'
                '<dl class="net-grid">'
                '<div><dt>Block height</dt><dd data-net="height">&mdash;</dd></div>'
                '<div><dt>Network hashrate</dt><dd data-net="hashrate">&mdash;</dd></div>'
                '<div><dt>Average block time</dt><dd data-net="block_time">&mdash;</dd></div>'
                '<div><dt>Issued</dt><dd data-net="issued">&mdash;</dd></div></dl>'
                '<p class="t-caption net-note" data-net-note></p>'
                f'<a class="pc-link" href="{com}/network/">Network status and DNA Map</a></section>')

    def search_card(self, com):
        """The explorer's search on both landing pages. A plain GET form to the explorer, which
        reads ?q= and classifies it with its own search(): the same parsing, and it works
        without script and before launch (the explorer then states its pre-launch state)."""
        return ('<section class="glass search-card" aria-labelledby="find-h">'
                f'<div class="card-head"><span class="t-label">{ic("blocks")}Block explorer</span>'
                '<span class="find-key t-caption" aria-hidden="true">Press <kbd class="kbd">/</kbd> to focus</span></div>'
                '<h2 class="pm-big" id="find-h">Search the chain</h2>'
                '<p id="find-help">Enter a block height or hash, transaction&nbsp;ID, wallet address or Q&#8209;ID name.</p>'
                f'<form class="find" role="search" action="{com}/explorer/" method="get" data-find>'
                '<label class="sr-only" for="findQ">Search the QUBIQOIN blockchain</label>'
                '<input id="findQ" name="q" type="search" placeholder="Height, hash or name.q" autocomplete="off" required '
                'autocapitalize="off" spellcheck="false" maxlength="200" aria-describedby="find-help" aria-keyshortcuts="/" data-find-input>'
                f'<button class="btn btn-primary" type="submit" aria-label="Search">{ic("search")}<span>Search</span></button></form>'
                '<nav class="find-links" aria-label="Explorer shortcuts">'
                f'<a href="{com}/explorer/#/blocks" data-find-block>{ic("cube")}<span>Browse blocks</span>'
                f'<b class="tnum"></b>{ic("arrow")}</a>'
                f'<a href="{com}/explorer/#/mining">{ic("pickaxe")}<span>Mining activity</span>{ic("arrow")}</a>'
                f'<a href="{com}/explorer/#/distribution">{ic("chart")}<span>Supply distribution</span>{ic("arrow")}</a>'
                f'<a href="{com}/q-id/">{ic("at")}<span>Q-ID lookup</span>{ic("arrow")}</a></nav>'
                f'<p class="t-caption find-note">{ic("shield")}<span>Search public data only. Never enter private keys or recovery words.</span></p></section>')

    def net_strip(self, com):
        """The live figures of the network, filled by site.js (and the DNA count by home.js). The
        labels stay visible with a dash when there is no data, next to the reason."""
        why = ("The DNA that serves this site did not answer." if self.launched
               else "Pre-launch: the QUBIQOIN Network has not launched, so there is nothing to measure yet.")
        cells = [("height", "Block height", ""), ("hashrate", "Network hashrate", "from credited shares"),
                 ("difficulty", "Difficulty", "of the tip, exact"), ("block_time", "Average block time", "target 60 seconds"),
                 ("dna", "DNA observed", "by this observer"), ("issued", "Issued", "of 21,000,000 QBQ nominal"),
                 ("mempool", "Mempool", "transactions waiting")]
        grid = "".join(f'<div><dt>{label}</dt><dd class="tnum" data-net="{key}">&mdash;</dd>' + (f"<span>{sub}</span>" if sub else "") + "</div>"
                       for key, label, sub in cells)
        pill = "Unavailable" if self.launched else "Pre-launch"
        return ('<section class="glass net-strip" data-net-card data-state="unavailable" aria-labelledby="net-h">'
                f'<div class="card-head"><h2 class="t-label" id="net-h">{ic("nodes")}QUBIQOIN Network now</h2>'
                f'<span class="pill" data-net-state>{pill}</span></div>'
                f'<p class="net-off"><b>Network data unavailable.</b> <span data-net-empty>{why}</span></p>'
                f'<dl class="net-grid">{grid}</dl>'
                '<div class="net-foot"><p class="t-caption net-note" data-net-note></p>'
                f'<a class="more" href="{com}/network/">Network status and DNA Map{ic("arrow")}</a></div></section>')

    def pulse_card(self, com):
        """The live DNA Map in the hero of both landing pages (home.js, pulsemap.js): how many DNA
        are online in how many countries, a line from each country to the seed DNA, a pulse on each
        new block or new waiting transactions. Without data or without script it says so and shows
        no number; the script fills it only from the API."""
        def both(pre, live):
            return live if self.launched else f'<span class="when-pre">{pre}</span><span class="when-live">{live}</span>'
        head = both("Pre-launch", "Network data unavailable")
        why = both("The network has not launched, so there is no DNA to draw.",
                   "The map is read live. If this message stays, the DNA that serves this site did not answer.")
        return ('<section class="glass pulse-card" id="dna-map" aria-labelledby="pulse-h" data-pulse-map>'
                f'<div class="card-head"><h2 class="t-label" id="pulse-h">{ic("globe")}DNA Map, live</h2>'
                '<span class="live-ind" data-live-ind hidden><span class="dot" aria-hidden="true"></span><span data-live-text>Live</span></span></div>'
                f'<p class="pm-head" data-pm-head><b class="pm-big pm-none">{head}</b> <span>{why}</span></p>'
                '<div class="pm-stage" data-pm-stage></div>'
                '<ul class="pm-chips" data-pm-chips aria-label="DNA counted per country" hidden></ul>'
                '<p class="t-caption pm-cap"><span data-pm-cap>Each line joins a country to the seed DNA that serves this page, which observes '
                'these DNA through its own connections.</span> DNA is what QUBIQOIN Network calls a node; counts sit at country centres, '
                'never at a DNA.</p>'
                '<div class="pm-foot"><p class="t-caption pm-tick" data-pm-tick></p>'
                f'<a class="more" href="{com}/network/#map">The full DNA Map{ic("arrow")}</a></div>'
                '<p class="t-caption pm-credit" data-pm-credit hidden></p></section>')

    def release_state(self, org):
        if self.release:
            return (f'<p><b>Release {html.escape(self.release["version"])}</b> is listed on the download page from the signed manifest, '
                    f'with the SHA-256 checksum of every file.</p>')
        return ('<p><b>No signed release has been published yet.</b> The download page lists files only from a signed release '
                'manifest, so until the first release it shows none. The programs can be built from the source code today.</p>')

    def steps(self, com, org):
        first = ("Get the desktop wallet for Windows from the download page. Every file is listed with its checksum. "
                 "Linux gets the DNA and the miner; a Linux desktop wallet is planned."
                 if self.release else
                 "The desktop wallet for Windows. No release has been published yet; the download page lists files only when one is.")
        return ('<ol class="steps">'
                f'<li class="glass"><h3 class="t-h3">Download the wallet</h3><p>{first}</p><a class="more" href="{org}/download/">Go to downloads{ic("arrow")}</a></li>'
                '<li class="glass"><h3 class="t-h3">Create and back up your wallet</h3><p>Your keys are made on your device. Write the recovery phrase on paper: '
                f'without it nobody can restore the wallet, the project included.</p><a class="more" href="{org}/start/#backup">How backup works{ic("arrow")}</a></li>'
                '<li class="glass"><h3 class="t-h3">Start mining</h3><p>Mine QBQ on your CPU or GPU from the wallet. No pool is required: consensus credits shares itself. Rewards are proportional when miners follow '
                f'the reference software; see the <a href="{org}/docs/mining/reward-economics/">measured exceptions</a>.</p>'
                f'<a class="more" href="{com}/mining/">Mining and calculator{ic("arrow")}</a></li></ol>')

    def fill(self, text, site, extra=None, markdown=False):
        """{{#prelaunch}}..{{/prelaunch}} and {{#launched}}..{{/launched}} blocks, then {{name}} values.

        A build made after launch keeps only the launched text. A pre-launch build keeps BOTH,
        each in a wrapper: the pre-launch text is what the page shows, and when the API answers
        (site.js sets <html class="is-live">) the stylesheet swaps to the launched text. So the
        same files stay truthful when the network starts, without a rebuild. Markdown sources
        can not carry the wrappers, so there only the text of the build's own state is kept."""
        if self.launched or markdown:
            keep, drop = ("launched", "prelaunch") if self.launched else ("prelaunch", "launched")
            text = re.sub(r"\{\{#" + drop + r"\}\}.*?\{\{/" + drop + r"\}\}", "", text, flags=re.S)
            text = text.replace("{{#" + keep + "}}", "").replace("{{/" + keep + "}}", "")
        else:
            def wrap(cls):
                def one(m):
                    body = m.group(1)
                    tag = "div" if re.search(r"<(p|div|h[1-6]|ul|ol|dl|section|article|table|form)\b", body) else "span"
                    return f'<{tag} class="{cls}">{body}</{tag}>'
                return one
            text = re.sub(r"\{\{#prelaunch\}\}(.*?)\{\{/prelaunch\}\}", wrap("when-pre"), text, flags=re.S)
            text = re.sub(r"\{\{#launched\}\}(.*?)\{\{/launched\}\}", wrap("when-live"), text, flags=re.S)
        values = self.variables(site)
        values.update(extra or {})

        def sub(m):
            name = m.group(1)
            if name.startswith("ic:"):
                return ic(name[3:])
            if name.startswith("os:"):
                return os_logo(name[3:])
            if name.startswith("diagram:"):
                return diagrams.render(name[8:], self.docs.c)
            if name.startswith("spec:"):
                return self.docs.fmt(name[5:])
            if name.startswith("doc:"):
                return self.docs.href(site, "doc-" + name[4:])
            if name == "emission":
                return self.docs.emission()
            if name not in values:
                fail(f"unknown template value {{{{{name}}}}}")
            return values[name]

        return re.sub(r"\{\{([a-z_:0-9.-]+)\}\}", sub, text)

    # ---- header and footer (the same four groups on both domains)

    def nav_item(self, site, page, item):
        label, target, path, key, icon, desc = item
        current = ' aria-current="page"' if (page["nav"] == key or (page["site"] == target and page["path"] == path)) else ""
        return (f'<a class="nav-item" href="{self.site_base(site, target)}{path}"{current}><span class="nav-ic">{ic(icon)}</span>'
                f'<span class="nav-tx"><b>{html.escape(label)}</b><em>{html.escape(desc)}</em></span></a>')

    def header(self, site, page):
        e = html.escape
        active = P.nav_group_of(page)
        groups, mobile = "", ""
        for g in P.NAV_GROUPS:
            hs, hp = g["home"]
            items = "".join(f"<li>{self.nav_item(site, page, it)}</li>" for it in g["items"])
            on = " is-active" if g["id"] == active else ""
            groups += (f'<li class="nav-group{on}" data-nav-group>'
                       f'<a class="nav-top" href="{self.site_base(site, hs)}{hp}" data-nav-top aria-controls="nav-panel-{g["id"]}">'
                       f'{ic(g["icon"])}<span>{e(g["title"])}</span>{ic("caret", "ic nav-caret")}</a>'
                       f'<div class="nav-panel" id="nav-panel-{g["id"]}" data-nav-panel><p class="t-label nav-panel-h">{e(g["title"])}</p><ul>{items}</ul></div></li>')
            mobile += (f'<section class="menu-group{on}" aria-labelledby="menu-h-{g["id"]}"><h2 class="t-label" id="menu-h-{g["id"]}">'
                       f'{ic(g["icon"])}{e(g["title"])}</h2><ul>{items}</ul></section>')
        status = "Checking network" if self.launched else "Pre-launch"
        talks_current = ' aria-current="page"' if page["key"] == "talks" else ""
        theme_btn = ('<button class="btn btn-ghost btn-icon theme-btn head-theme" type="button" data-qbq-theme-toggle aria-pressed="true" '
                     f'aria-label="Dark theme">{ic("theme")}</button>')
        search = (f'<button class="btn btn-ghost btn-icon head-search" type="button" data-docs-search aria-label="Search the documentation" '
                  f'aria-keyshortcuts="Control+K Meta+K">{ic("search")}</button>' if site == "org" else "")
        return f"""<header class="site-head float" id="site-head">
  <div class="wrap site-head-in">
    <a class="logo" href="/" aria-label="{e(P.SITES[site]['name'])} home">
      <img class="only-light" src="/assets/brand/qubiqoin-lockup-horizontal-light.svg" alt="QBQ" width="113" height="32">
      <img class="only-dark" src="/assets/brand/qubiqoin-lockup-horizontal-dark.svg" alt="QBQ" width="113" height="32">
    </a>
    <nav class="nav" aria-label="Main"><ul class="nav-list">{groups}</ul></nav>
    <div class="head-tools">
      <a class="pill net-pill" id="netStatus" href="{self.site_base(site, 'com')}/network/" data-net-status><span class="dot" aria-hidden="true"></span><span data-net-status-text>{status}</span></a>
      <a class="btn btn-sm head-talks" href="{self.site_base(site, 'com')}/talks/"{talks_current}>{ic('people')}Talks</a>
      {search}
      {theme_btn}
      <a class="btn btn-primary btn-sm head-cta" href="{self.site_base(site, 'org')}/download/">{ic('download')}Download</a>
      <details class="menu" id="menu">
        <summary class="btn btn-icon" aria-label="Menu">{ic('menu')}</summary>
        <nav class="menu-panel" aria-label="All pages">
          {mobile}
          <div class="menu-tools"><button class="btn theme-btn menu-theme" type="button" data-qbq-theme-toggle aria-pressed="true">{ic("theme")}<span>Light or dark theme</span></button>
          <a class="btn btn-primary" href="{self.site_base(site, 'org')}/download/">{ic('download')}Download the wallet</a></div>
        </nav>
      </details>
    </div>
  </div>
</header>"""

    def footer(self, site):
        e = html.escape
        cols = ""
        for g in P.NAV_GROUPS:
            links = [(label, t, p, icon) for label, t, p, _, icon, _ in g["items"]] + P.FOOTER_EXTRA.get(g["id"], [])
            lis = "".join(f'<li><a href="{self.site_base(site, t)}{p}">{ic(icon)}<span>{e(label)}</span></a></li>' for label, t, p, icon in links)
            cols += f'<div class="foot-col"><h2 class="t-label">{ic(g["icon"])}{e(g["title"])}</h2><ul>{lis}</ul></div>'
        state = ("" if self.launched else
                 '<p class="foot-state" data-prelaunch><b>Pre-launch.</b> The QUBIQOIN Network has not launched. No QBQ exists yet.</p>')
        return f"""<footer class="site-foot">
  <div class="wrap">
    <div class="foot-top">
      <div class="foot-brand">
        <img class="only-light" src="/assets/brand/qubiqoin-lockup-horizontal-light.svg" alt="QBQ" width="113" height="32" loading="lazy">
        <img class="only-dark" src="/assets/brand/qubiqoin-lockup-horizontal-dark.svg" alt="QBQ" width="113" height="32" loading="lazy">
        <p>{e(P.SLOGAN)}</p>
        {state}
        <p><a class="foot-src" href="{P.REPO}" rel="noopener">{ic("code")}<span>Source code on GitHub</span></a></p>
      </div>
      <nav class="foot-cols" aria-label="Site map">{cols}</nav>
    </div>
    <div class="foot-legal">
      <p>QUBIQOIN is derived from Genoryn Krypton (<a href="{P.UPSTREAM}" rel="noopener">{P.UPSTREAM}</a>). Licensed under MIT OR Apache-2.0.</p>
      <p>Internal review only. No independent audit or investment advice. We use no analytics. Signing in to Talks sets a session cookie. <a href="{self.site_base(site, 'org')}/privacy/">Privacy</a></p>
    </div>
  </div>
</footer>"""

    # ---- generated blocks

    def faq_html(self, site):
        out = ['<nav class="chip-row" aria-label="Topics">' +
               "".join(f'<a class="tag" href="#{gid}">{html.escape(title)}</a>' for gid, title, _ in self.faq_shown) + "</nav>"]
        for gid, title, pairs in self.faq_shown:
            qa = "".join(f'<details class="glass qa"><summary>{html.escape(q)}</summary><div class="qa-a"><p>{a}</p></div></details>' for q, a in pairs)
            out.append(f'<section class="faq-group" id="{gid}" aria-labelledby="h-{gid}"><h2 class="t-h3" id="h-{gid}">{html.escape(title)}</h2>{qa}</section>')
        return self.fill("\n".join(out), site)

    def faq_pairs(self, site):
        return [(q, self.fill(a, site)) for _, _, pairs in self.faq for q, a in pairs]

    def brand_html(self):
        e = html.escape
        svgs = sorted((DESIGN / "brand").glob("*.svg"))
        pngs = sorted((DESIGN / "brand" / "png").glob("*.png")) if (DESIGN / "brand" / "png").is_dir() else []

        def words(stem):
            return stem.replace("qubiqoin-", "").replace("-", " ")

        cards = ""
        for f in svgs:
            dark = any(k in f.stem for k in ("-dark", "on-dark", "white"))
            cards += (f'<figure class="brand-card"><div class="brand-art{" on-dark" if dark else ""}">'
                      f'<img src="/assets/brand/{e(f.name)}" alt="QUBIQOIN {e(words(f.stem))}" loading="lazy" width="160" height="64"></div>'
                      f'<figcaption><span>{e(words(f.stem).capitalize())}</span>'
                      f'<a href="/assets/brand/{e(f.name)}" download>Download SVG<span class="sr-only"> of the {e(words(f.stem))}</span></a></figcaption></figure>')
        rows = "".join(f'<li><a href="/assets/brand/png/{e(f.name)}" download>{e(f.name)}</a></li>' for f in pngs)
        kit_path = self.out / "com" / "brand" / BRAND_KIT
        file_size = size_text(kit_path.stat().st_size)
        kit_version = hashlib.sha256(kit_path.read_bytes()).hexdigest()[:10]
        kit = (f'<p><a class="btn btn-primary" href="/brand/{BRAND_KIT}?v={kit_version}" download>{ic("download")}'
               f'Download the brand kit (ZIP, {file_size})</a></p>')
        png_block = f'<h3 class="t-h3">PNG files</h3><ul class="file-list">{rows}</ul>' if rows else ""
        profiles = ""
        for key, title in (("dark", "Dark"), ("wide", "Extra margin"), ("light", "Light"), ("red", "Red")):
            stem = f"/assets/brand/png/qubiqoin-github-{key}"
            profiles += (f'<figure class="brand-card"><div class="brand-art brand-avatar">'
                         f'<img src="{stem}-512.png" width="96" height="96" alt="{title} in a circular crop"></div>'
                         f'<figcaption><b>{title}</b><span>'
                         f'<a href="{stem}-1024.png" download>1024 px<span class="sr-only"> {title} PNG</span></a> · '
                         f'<a href="{stem}-512.png" download>512 px<span class="sr-only"> {title} PNG</span></a>'
                         f'</span></figcaption></figure>')
        return (f'{kit}<h3 class="t-h3" id="github">GitHub profile pictures</h3>'
                f'<p>Preview the circular crop. Download a square PNG and keep the zoom at its minimum. '
                f'Choose Extra margin for more space around the mark.</p>'
                f'<div class="brand-grid">{profiles}</div>'
                f'<h3 class="t-h3">SVG files</h3><div class="brand-grid">{cards}</div>{png_block}')

    # ---- one page

    def content(self, site, page):
        if page["doc"]:
            return self.docs.layout(site, page)
        extra = {}
        text = (ROOT / "pages" / page["src"]).read_text(encoding="utf-8")
        if "{{faq}}" in text:
            extra["faq"] = self.faq_html(site)
        if "{{brand_files}}" in text:
            extra["brand_files"] = self.brand_html()
        if "{{downloads}}" in text:
            extra["downloads"] = downloads_html(self.release)
        if "{{wallet_downloads}}" in text:
            extra.update(walletpage.blocks(self.release, self.docs.c, size_text))
        if "{{docs_index}}" in text:
            extra["docs_index"] = self.docs.hub(site)
        if "{{no_release_note}}" in text:
            # shown while no release manifest exists; with one, the page lists its files instead
            extra["no_release_note"] = "" if self.release else self.fill(NO_RELEASE_NOTE, site)
        if "{{release_line}}" in text:
            extra["release_line"] = (f'Current release: <b class="tnum">{html.escape(self.release["version"])}</b>.' if self.release
                                     else "No release has been published yet.")
        return self.fill(text, site, extra)

    def lastmod(self, page):
        src = page["src"]
        if not page["doc"]:
            files = ([ROOT / "pages" / src] + ([ROOT / "faq.py"] if page["key"] == "faq" else []) + ([ROOT / "docsmap.py"] if page["key"] == "docs" else [])
                     + ([ROOT / "walletpage.py"] if page["key"] == "wallet" else []))
        elif src.startswith("@spec:") or src == "@protocol-index":
            files = [docsite.SPEC_MD]
        elif src.startswith("@api:"):
            files = [docsite.API_MD]
        elif src.startswith("@repo:"):
            files = [REPO_ROOT / src[6:].split("#")[0]]
        elif src == "@stub":
            files = [ROOT / "docsmap.py"]
        else:
            files = [ROOT / "docs" / src]
        t = max(x.stat().st_mtime for x in files if x.exists())
        changed = datetime.datetime.fromtimestamp(t, datetime.timezone.utc).date().isoformat()
        if self.release and page["site"] == "org" and page["key"] in ("home", "wallet", "download"):
            changed = max(changed, self.release["date"])
        return changed

    def csp(self, site):
        connect = "'self'" + ("" if self.api_origin in ("",) else " " + self.api_origin)
        # the explorer's search box on qubiqoin.org submits to the explorer on qubiqoin.com
        forms = "'self'" + ("" if site == "com" else " " + re.match(r"https?://[^/]+", self.links["com"]).group(0))
        return ("default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; "
                f"connect-src {connect}; base-uri 'none'; form-action {forms}")

    def render(self, site, page):
        ctx = {"og_image": "/assets/icons/og-image.png",
               "twitter_image": "/assets/icons/twitter-card.png" if (DESIGN / "icons" / "twitter-card.png").is_file() else "/assets/icons/og-image.png",
               "width": 1200, "height": 630, "alt": seo.OG_ALT,
               "theme_color": self.colors["background"], "lastmod": self.lastmod, "release": self.release,
               "faq_pairs": self.faq_pairs(site), "plain": lambda a: html.unescape(re.sub(r"<[^>]+>", "", a))}
        names = list(page["scripts"]) + (["docs.js"] if site == "org" and "docs.js" not in page["scripts"] else [])
        scripts = "\n".join(f'<script type="module" src="/s/{s}"></script>' for s in names)
        content = section_art.illustrate(self.content(site, page), page["key"])
        self.texts[(site, page["key"])] = htmltext.to_text(content)
        images = seo.page_images(content)
        self.images[page["key"]] = images
        ctx.update(seo.preview(page, images) or {})
        preload = "\n".join(f'<link rel="preload" href="/assets/fonts/{f}" as="font" type="font/woff2" crossorigin>'
                            for f in ("space-grotesk-700.woff2", "inter-400.woff2") if (DESIGN / "fonts" / f).is_file())
        prelaunch_band = ("" if self.launched or page["hidden"] else
                          '<div class="prelaunch-band" data-prelaunch role="status"><div class="wrap">' + ic("info") +
                          '<span><b>Pre-launch.</b> The QUBIQOIN Network has not launched yet.<span class="band-more"> Nothing can be mined, bought or sold today.</span>'
                          '<span class="band-test" data-band-test hidden></span></span></div></div>')
        out = self.base
        for k, v in {
            "csp": html.escape(self.csp(site), quote=True), "title": html.escape(page["title"]),
            "description": html.escape(page["desc"], quote=True), "seo": seo.head(page, ctx), "preload": preload,
            "page_scripts": scripts, "site": site, "key": page["key"], "loader": self.loader,
            "page_styles": ('<link rel="stylesheet" href="/s/docs.css">' if page["doc"] or page["key"] == "docs"
                            else '<link rel="stylesheet" href="/s/talks-room.css">' if page["key"] == "talks"
                            else '<link rel="stylesheet" href="/s/explorer.css">' if page["key"] == "explorer"
                            else ''.join(f'<link rel="stylesheet" href="/s/{name}.css">' for name in ("exchange-terminal","quote-chart","quote-ticket"))
                            if page["key"] in ("echange", "legacy-market")
                            else '<link rel="stylesheet" href="/s/home.css">' + ('<link rel="stylesheet" href="/s/market-window.css">' if page["site"] == "com" else "") if page["key"] == "home" else ""),
            "header": self.header(site, page), "prelaunch_band": prelaunch_band, "content": content,
            "footer": self.footer(site), "launch_state": "launched" if self.launched else "prelaunch",
        }.items():
            out = out.replace("<!--" + k + "-->", v)
        return out

    # ---- assets and versions

    def copy_assets(self, site):
        dest = self.out / site
        shutil.copytree(DESIGN, dest / "assets")
        # Keep obsolete trading modules out of both public sites.
        shutil.copytree(ROOT / "shared", dest / "s", ignore=shutil.ignore_patterns(
            "market-quote.js", "order-tools.js", "exchange-chart.js"))
        # Use the reviewed PNGs shown in GitHub. Keep operational evidence, old
        # releases and unreferenced captures out of the public website bundle.
        for name, path in gallery.captures(site).items():
            shutil.copy(path, dest / "s" / "img" / name)
        if site == "org":
            shutil.copy(ROOT.parent / "docs" / "QCoin-Whitepaper.pdf", dest / "s" / "QCoin-Whitepaper.pdf")
        (dest / "s" / "icons.svg").write_text(icons.sprite(), encoding="utf-8", newline="\n")
        # shared/spec.js is a tracked file, so the scripts load from the source tree too (the tests import them
        # there). It must be exactly what the specification gives today; the built copy is written from the specification.
        tracked = ROOT / "shared" / "spec.js"
        if not tracked.is_file() or tracked.read_text(encoding="utf-8") != self.spec_js():
            if not self.args.write_spec_js:
                fail("website/shared/spec.js does not match docs/spec/consensus-v1.md. Regenerate it: python website/build.py --write-spec-js")
            tracked.write_text(self.spec_js(), encoding="utf-8", newline="\n")
            print("wrote", tracked)
        (dest / "s" / "spec.js").write_text(self.spec_js(), encoding="utf-8", newline="\n")
        (dest / "data").mkdir()
        shutil.copy(ROOT / "data" / "devices.json", dest / "data" / "devices.json")
        shutil.copy(DESIGN / "icons" / "favicon.ico", dest / "favicon.ico")
        if site == "com":
            build_brand_kit.write_kit(dest / "brand" / BRAND_KIT)

    def spec_js(self):
        """shared/spec.js: the consensus constants the pages' scripts quote, generated from the
        specification (specdata.py), so a script never carries a hand-typed copy. The build stops
        if the tracked file differs from what the specification gives."""
        c = self.docs.c
        keys = ("ml_sig_bytes", "slh_sig_bytes", "key_bundle_bytes", "auth_bytes", "header_bytes", "share_window", "share_ratio",
                "shares_per_block", "payouts_per_block", "target_spacing", "maturity", "payout_interval", "qid_open", "qid_period", "qid_grace")
        return ("// Generated by `python website/build.py --write-spec-js` from docs/spec/consensus-v1.md (website/specdata.py).\n"
                "// Do not edit: the build stops when this file and the specification disagree.\n"
                "export default " + json.dumps({k: c[k] for k in keys}, indent=2) + ";\n")

    def config_js(self, site, version):
        cfg = {"api": self.api, "launched": self.launched, "site": site, "sites": self.links,
               "canonical": {k: v["url"] for k, v in P.SITES.items()}, "version": version, "seed": self.seed}
        return ("// Generated by website/build.py. The one place the pages learn the API base URL and the launch state.\n"
                "export default " + json.dumps(cfg, indent=2) + ";\n")

    def version_site(self, site):
        """Content hashes: one per design asset, and one for the module graph (/s and
        config.js), because modules import each other by URL and must agree on it."""
        dest = self.out / site
        h = hashlib.sha256()
        for f in sorted((dest / "s").rglob("*")):
            if f.is_file():
                h.update(f.relative_to(dest).as_posix().encode() + b"\0" + f.read_bytes())
        h.update(self.config_js(site, "").encode())
        graph = h.hexdigest()[:10]
        (dest / "config.js").write_text(self.config_js(site, graph), encoding="utf-8")
        spec = re.compile(r"""(\bfrom\s*|\bimport\s*\(\s*|\bimport\s+)(["'])(\.{1,2}/[^"'?]+\.js)\2""")
        for f in (dest / "s").glob("*.js"):
            text = f.read_text(encoding="utf-8")
            new = spec.sub(lambda m: f"{m.group(1)}{m.group(2)}{m.group(3)}?v={graph}{m.group(2)}", text)
            if new != text:
                f.write_text(new, encoding="utf-8")
        versions = {}
        for f in (dest / "assets").rglob("*"):
            if f.is_file():
                versions["/" + f.relative_to(dest).as_posix()] = hashlib.sha256(f.read_bytes()).hexdigest()[:10]
        for name in ("favicon.ico",):
            versions["/" + name] = hashlib.sha256((dest / name).read_bytes()).hexdigest()[:10]
        return graph, versions

    def add_versions(self, text, graph, versions):
        def sub(m):
            path = m.group(2)
            if path.startswith("/assets/fonts/"):
                return m.group(0)       # tokens.css names the fonts without a version; a preload must use the same URL
            if path.startswith("/s/") or path == "/config.js" or path.startswith("/data/"):
                v = graph
            else:
                v = versions.get(path)
            return f'{m.group(1)}"{path}?v={v}{m.group(3) or ""}"' if v else m.group(0)

        return re.sub(r'((?:href|src)=)"(/(?:assets|s|data)/[^"?#]+|/config\.js|/favicon\.ico)(#[^"]*)?"', sub, text)

    # ---- the whole build

    def run(self):
        check_design()
        if self.out.exists():
            shutil.rmtree(self.out)
        for site in P.SITES:
            dest = self.out / site
            dest.mkdir(parents=True)
            self.copy_assets(site)
            graph, versions = self.version_site(site)
            self.images = {}
            for page in P.by_site(site):
                text = self.add_versions(self.render(site, page), graph, versions)
                if page["path"].endswith(".html"):
                    target = dest / page["path"].lstrip("/")
                else:
                    target = dest / page["path"].strip("/") / "index.html"
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_text(text, encoding="utf-8", newline="\n")
            ctx = {"lastmod": self.lastmod, "images": self.images}
            (dest / "sitemap.xml").write_text(seo.sitemap(site, ctx), encoding="utf-8", newline="\n")
            (dest / "robots.txt").write_text(seo.robots(site), encoding="utf-8", newline="\n")
            (dest / "llms.txt").write_text(seo.llms(site, self.launched, self.release), encoding="utf-8", newline="\n")
            (dest / "llms-full.txt").write_text(seo.llms_full(site, self.launched, self.release, self.texts), encoding="utf-8", newline="\n")
            if site == "org":
                for page in P.docs():
                    self.docs.collect(page)
                (dest / "docs" / "search-index.json").write_text(self.docs.search_index(), encoding="utf-8", newline="\n")
            (dest / "site.webmanifest").write_text(seo.manifest(site, self.colors), encoding="utf-8", newline="\n")
            (dest / ".well-known").mkdir()
            (dest / ".well-known" / "security.txt").write_text(seo.security_txt(site, self.today), encoding="utf-8", newline="\n")
            if self.args.indexnow:
                (dest / f"{self.args.indexnow}.txt").write_text(self.args.indexnow, encoding="utf-8")
            n = len(P.by_site(site))
            print(f"built {dest}  ({n} pages, {len(P.public(site))} in the sitemap, module graph {graph})")
        print("api:", self.api, "| state:", "launched" if self.launched else "pre-launch", "| release:",
              (self.release["version"] + (" (signature verified)" if self.release["verified"] else " (UNVERIFIED PREVIEW)")) if self.release else "none (no manifest)")


def main(argv=None):
    ap = argparse.ArgumentParser(description="Build qubiqoin.com and qubiqoin.org into website/dist.")
    ap.add_argument("--api", default=DEFAULT_API)
    ap.add_argument("--out", default=None)
    ap.add_argument("--launched", action="store_true")
    ap.add_argument("--com-url", default=None)
    ap.add_argument("--org-url", default=None)
    ap.add_argument("--indexnow", default=None)
    ap.add_argument("--release-manifest", default=None)
    ap.add_argument("--release-sig", default=None)
    ap.add_argument("--release-key", default=None)
    ap.add_argument("--allow-unverified-manifest", action="store_true")
    ap.add_argument("--seed-geo", default=None, help="CC:LAT:LON of the DNA behind --api, for the hub of the live DNA Map")
    ap.add_argument("--write-spec-js", action="store_true", help="rewrite website/shared/spec.js from the specification when it is out of date")
    args = ap.parse_args(argv)
    if args.indexnow and not re.fullmatch(r"[A-Za-z0-9-]{8,128}", args.indexnow):
        fail("--indexnow: the key must be 8 to 128 letters, digits or dashes")
    Build(args).run()


if __name__ == "__main__":
    main()
