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
    .well-known/security.txt, site.webmanifest, favicon.ico and, when a key is given,
    the IndexNow key file;
  * renders the documentation from Markdown (website/docs, and docs/spec/api.md for /docs/api/);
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
  --release-manifest FILE the release manifest (see below). Default: website/data/release/qubiqoin-mainnet.manifest
                          when that file exists.
  --release-sig FILE      its detached signature. Default: the manifest's path plus ".sig".
  --release-key FILE      the release public key. Default: release-keys/production.pub at the repository root.
  --allow-unverified-manifest
                          PREVIEW ONLY: list a manifest without checking its signature, on any network. The
                          download page then carries a visible notice that it is an unverified preview.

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

import faq as F      # noqa: E402
import md            # noqa: E402
import pages as P    # noqa: E402
import release as R  # noqa: E402
import seo           # noqa: E402

REPO_ROOT = ROOT.parent
DESIGN = REPO_ROOT / "design" / "assets"
BRAND_KIT = REPO_ROOT / "design" / "dist" / "qubiqoin-brand-kit.zip"
API_MD = REPO_ROOT / "docs" / "spec" / "api.md"
DEFAULT_API = "https://api.qubiqoin.com"
DEFAULT_MANIFEST = ROOT / "data" / "release" / "qubiqoin-mainnet.manifest"
DEFAULT_RELEASE_KEY = REPO_ROOT / "release-keys" / "production.pub"

# Files of the design system this build cannot work without.
DESIGN_REQUIRED = ["tokens.css", "fx.css", "fx.js", "theme-init.js", "loader/qbq-loader.css", "loader/qbq-loader.js",
                   "loader/loader.html", "brand/qubiqoin-wordmark-light.svg", "brand/qubiqoin-wordmark-dark.svg",
                   "brand/qubiqoin-mark-blue.svg", "icons/favicon.ico", "icons/favicon-32.png", "icons/apple-touch-icon.png",
                   "icons/icon-192.png", "icons/icon-512.png", "icons/icon-maskable-512.png", "icons/og-image.png"]

PLATFORMS = R.OS_NAMES
SOON = ["macOS", "iOS"]

# Line icons on a 24 x 24 grid, drawn with the text colour (class .ic of the design system).
ICONS = {
    "download": '<path d="M12 4v11M7.5 10.5 12 15l4.5-4.5"/><path d="M5 19h14"/>',
    "arrow": '<path d="M5 12h14M13 6l6 6-6 6"/>',
    "menu": '<path d="M4 7.5h16M4 12h16M4 16.5h16"/>',
    "theme": '<circle cx="12" cy="12" r="8.5"/><path d="M12 3.5a8.5 8.5 0 0 1 0 17Z" fill="currentColor" stroke="none"/>',
    "search": '<circle cx="11" cy="11" r="6.5"/><path d="m16 16 4.5 4.5"/>',
    "check": '<path d="M5 12.5 10 17 19 7"/>',
    "info": '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 7.8h.01"/>',
    "warn": '<path d="M12 4 2.8 19.5h18.4Z"/><path d="M12 10v4.5M12 17h.01"/>',
    "shield": '<path d="M12 3l7 3v6c0 4.5-3 7.8-7 9-4-1.2-7-4.5-7-9V6z"/><path d="M9 12l2 2 4-4"/>',
    "key": '<circle cx="8" cy="15" r="4"/><path d="M11 12 20 3M16 7l3 3M13.5 9.5l2 2"/>',
    "cube": '<path d="M12 2.8 20 7.3v9.4L12 21.2 4 16.7V7.3Z"/><path d="M4 7.3 12 12l8-4.7M12 12v9.2"/>',
    "chip": '<rect x="6" y="6" width="12" height="12" rx="2"/><rect x="9.5" y="9.5" width="5" height="5" rx="1"/><path d="M9 3v3M15 3v3M9 18v3M15 18v3M3 9h3M3 15h3M18 9h3M18 15h3"/>',
    "chart": '<path d="M4 19V5M4 19h16"/><path d="m7.5 14 3.5-4 3 2.5L19 7"/>',
    "swap": '<path d="M4 8h14l-3-3M20 16H6l3 3"/>',
    "globe": '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c2.5 2.6 3.7 5.6 3.7 9s-1.2 6.4-3.7 9c-2.5-2.6-3.7-5.6-3.7-9S9.5 5.6 12 3Z"/>',
    "wallet": '<path d="M4 7.5A2.5 2.5 0 0 1 6.5 5H17a1 1 0 0 1 1 1v2"/><path d="M4 7.5v10A2.5 2.5 0 0 0 6.5 20H19a1 1 0 0 0 1-1V9a1 1 0 0 0-1-1H6.5A2.5 2.5 0 0 1 4 5.5"/><circle cx="16" cy="14" r="1.3"/>',
    "doc": '<path d="M6 3h8l4 4v13a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1Z"/><path d="M14 3v4h4M8.5 12h7M8.5 16h7"/>',
    "code": '<path d="m8 8-4 4 4 4M16 8l4 4-4 4M13.5 5l-3 14"/>',
    "eye": '<path d="M2.5 12c1-2 4.5-6 9.5-6s8.5 4 9.5 6c-1 2-4.5 6-9.5 6s-8.5-4-9.5-6Z"/><circle cx="12" cy="12" r="3"/>',
    "layers": '<path d="M12 3 3 8l9 5 9-5zM3 12l9 5 9-5M3 16l9 5 9-5"/>',
    "clock": '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
    "tag": '<path d="M3 12V4h8l10 10-8 8z"/><circle cx="7.5" cy="7.5" r="1.2"/>',
    "node": '<rect x="3" y="4" width="18" height="7" rx="2"/><rect x="3" y="13" width="18" height="7" rx="2"/><path d="M7 7.5h.01M7 16.5h.01"/>',
    "scale": '<path d="M12 3v18M5 7h14M7 7l-3 7a3 3 0 0 0 6 0zM17 7l-3 7a3 3 0 0 0 6 0z"/>',
    "people": '<path d="M16 19v-1.5A3.5 3.5 0 0 0 12.5 14h-5A3.5 3.5 0 0 0 4 17.5V19M10 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7M20 19v-1.5a3.5 3.5 0 0 0-2.6-3.4M15 4.2a3.5 3.5 0 0 1 0 6.6"/>',
    "bug": '<rect x="8" y="8" width="8" height="11" rx="4"/><path d="M9.5 8a2.5 2.5 0 0 1 5 0M4 13h4M16 13h4M5 7.5 8.3 10M19 7.5 15.7 10M5 19.5 8.3 17M19 19.5 15.7 17M12 12v7"/>',
    "ban": '<circle cx="12" cy="12" r="9"/><path d="M5.6 5.6l12.8 12.8"/>',
    "copy": '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>',
    "close": '<path d="m6 6 12 12M18 6 6 18"/>',
}


def ic(name, cls="ic"):
    return f'<svg class="{cls}" aria-hidden="true" focusable="false"><use href="#i-{name}"/></svg>'


def sprite():
    syms = "".join(f'<symbol id="i-{k}" viewBox="0 0 24 24">{v}</symbol>' for k, v in ICONS.items())
    return f'<svg class="sprite" width="0" height="0" aria-hidden="true" focusable="false">{syms}</svg>'


def fail(message):
    raise SystemExit("build: " + message)


# ------------------------------------------------------------------ design inputs

def check_design():
    missing = [f for f in DESIGN_REQUIRED if not (DESIGN / f).is_file()]
    if missing:
        fail("the design system is not complete yet, missing in design/assets: " + ", ".join(missing))


def token(css, name, block_start=":root, [data-theme=\"light\"]"):
    """The value of a custom property in the light block of tokens.css (read, never copied
    into this repository's own files)."""
    at = css.find(block_start)
    scope = css[at:] if at >= 0 else css
    m = re.search(r"--" + re.escape(name) + r"\s*:\s*([^;]+);", scope)
    return m.group(1).strip() if m else None


def design_colors():
    css = (DESIGN / "tokens.css").read_text(encoding="utf-8")
    background = token(css, "bg-app") or "#ffffff"
    theme = token(css, "brand-blue", ":root {") or token(css, "accent") or "#2563eb"
    if not re.fullmatch(r"#[0-9a-fA-F]{3,8}", background):
        background = "#ffffff"
    if not re.fullmatch(r"#[0-9a-fA-F]{3,8}", theme):
        theme = "#2563eb"
    return {"background": background, "theme": theme}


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
    soon = "".join(f'<li class="dl-soon"><span class="dl-os">{e(name)}</span><span class="pill">Coming soon</span></li>' for name in SOON)
    if not release:
        rows = "".join(f'<li><span class="dl-os">{e(name)}</span><span class="pill">Not published yet</span></li>' for name in PLATFORMS.values())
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
    out.append(f'<p class="t-lead dl-version">Version <b class="tnum">{e(version)}</b>, published {e(release["date"])}'
               + ("" if release["network"] == "mainnet" else f' for {e(release["network"])}')
               + f'. <a href="{e(R.notes_url(version))}" rel="noopener">Release notes on GitHub</a>.</p>')
    if release["mandatory"]:
        out.append('<div class="notice warn" role="note">' + ic("info") + '<div><b>This release is marked mandatory.</b> Older versions are expected to stop '
                   'working correctly with the network.</div></div>')
    for key, name in PLATFORMS.items():
        files = [a for a in release["assets"] if R.PLATFORMS[a["platform"]][0] == key]
        out.append(f'<section class="glass dl-card" aria-labelledby="dl-{key}"><h2 class="t-h3" id="dl-{key}">{e(name)}</h2>')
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

    # ---- links and variables

    def site_base(self, site, target):
        """Prefix of a link from `site` to a page of `target`: empty on the same site."""
        return "" if site == target else self.links[target]

    def variables(self, site):
        com, org = self.site_base(site, "com"), self.site_base(site, "org")
        return {"com": com, "org": org, "repo": P.REPO, "upstream": P.UPSTREAM, "founder": P.FOUNDER, "api": self.api,
                "com_host": "qubiqoin.com", "org_host": "qubiqoin.org",
                "price_card": self.price_card(com, "compact"), "price_card_full": self.price_card(com, "full"),
                "net_card": self.net_card(com), "steps": self.steps(com, org)}

    # ---- components shared by both landing pages. This markup is what a visitor without
    # script sees, so it states only what is true without any data; price.js and site.js
    # replace it with the live state.

    def price_card(self, com, size):
        if self.launched:
            pill, cls, main, sub, note = ("Unavailable", "", "Market data unavailable", "The market could not be read.",
                                          "No price is shown rather than an old or invented one.")
        else:
            pill, cls, main, sub, note = ("Pre-launch", " info", "Price forming", "No verified trades yet.",
                                          "Pre-launch: the network has not launched, so no trade can exist. A reference price "
                                          "appears only after enough verified BTC/QBQ swaps.")
        link = "" if size == "full" else f'<a class="pc-link" href="{com}/market/">Open the market</a>'
        return (f'<section class="glass price-card" data-price-card data-size="{size}" data-state="{"unavailable" if self.launched else "forming"}" aria-label="QBQ price">'
                '<div class="card-head"><h2 class="t-label">QBQ price <span class="pc-src">internal market, BTC/QBQ</span></h2>'
                f'<span class="pill{cls}">{pill}</span></div>'
                f'<p class="pc-main pc-words">{main}</p><p class="pc-sub">{sub}</p><p class="t-caption pc-note">{note}</p>{link}</section>')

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

    def steps(self, com, org):
        first = ("Get the desktop wallet for Windows or Linux from the download page. Every file is listed with its checksum."
                 if self.release else
                 "The desktop wallet for Windows and Linux. No release has been published yet; the download page lists files only when one is.")
        return ('<ol class="steps">'
                f'<li class="glass"><h3 class="t-h3">Download the wallet</h3><p>{first}</p><a class="more" href="{org}/download/">Go to downloads{ic("arrow")}</a></li>'
                '<li class="glass"><h3 class="t-h3">Create and back up your wallet</h3><p>Your keys are made on your device. Write the recovery phrase on paper: '
                f'without it nobody can restore the wallet, the project included.</p><a class="more" href="{org}/start/#backup">How backup works{ic("arrow")}</a></li>'
                '<li class="glass"><h3 class="t-h3">Start mining</h3><p>Mine QBQ on your CPU or GPU from the wallet. Rewards are proportional by shares, and no pool is required.</p>'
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
            if name not in values:
                fail(f"unknown template value {{{{{name}}}}}")
            return values[name]

        return re.sub(r"\{\{([a-z_:0-9-]+)\}\}", sub, text)

    # ---- header and footer (the same vocabulary on both domains)

    def header(self, site, page):
        e = html.escape
        links = []
        for label, target, path, key in P.NAV:
            current = ' aria-current="page"' if page["nav"] == key or (page["site"] == target and page["path"] == path) else ""
            links.append(f'<a href="{self.site_base(site, target)}{path}"{current}>{e(label)}</a>')
        nav = "".join(links)
        extra = "".join(f'<a href="{self.site_base(site, t)}{p}">{e(label)}</a>' for label, t, p in [
            ("Get started", "org", "/start/"), ("Why QUBIQOIN", "com", "/why-qubiqoin/"),
            ("Post-quantum security", "com", "/post-quantum/"), ("Q-ID names", "com", "/q-id/"),
            ("Swap", "com", "/swap/"), ("FAQ", "com", "/faq/"), ("About", "com", "/about/")])
        status = "Checking network" if self.launched else "Pre-launch"
        theme_btn = ('<button class="btn btn-ghost btn-icon theme-btn" type="button" data-qbq-theme-toggle aria-pressed="false" '
                     f'aria-label="Dark theme">{ic("theme")}</button>')
        return f"""<header class="site-head float" id="site-head">
  <div class="wrap site-head-in">
    <a class="logo" href="/" aria-label="{e(P.SITES[site]['name'])} home">
      <img class="only-light" src="/assets/brand/qubiqoin-wordmark-light.svg" alt="QUBIQOIN" width="130" height="32">
      <img class="only-dark" src="/assets/brand/qubiqoin-wordmark-dark.svg" alt="QUBIQOIN" width="130" height="32">
    </a>
    <nav class="nav-links" aria-label="Main">{nav}</nav>
    <div class="head-tools">
      <a class="pill net-pill" id="netStatus" href="{self.site_base(site, 'com')}/network/" data-net-status><span class="dot" aria-hidden="true"></span><span data-net-status-text>{status}</span></a>
      {theme_btn.replace('theme-btn', 'theme-btn head-theme')}
      <a class="btn btn-primary btn-sm head-cta" href="{self.site_base(site, 'org')}/download/">{ic('download')}Download</a>
      <details class="menu" id="menu">
        <summary class="btn btn-icon" aria-label="Menu">{ic('menu')}</summary>
        <nav class="menu-panel" aria-label="All pages">
          <div class="menu-main">{nav}</div>
          <div class="menu-more">{extra}</div>
          <div class="menu-tools">{theme_btn.replace('btn-icon theme-btn', 'theme-btn menu-theme').replace('</button>', '<span>Light or dark theme</span></button>')}</div>
        </nav>
      </details>
    </div>
  </div>
</header>"""

    def footer(self, site):
        e = html.escape
        cols = ""
        for title, items in P.FOOTER:
            lis = "".join(f'<li><a href="{self.site_base(site, t)}{p}">{e(label)}</a></li>' for label, t, p in items)
            cols += f'<div class="foot-col"><h2 class="t-label">{e(title)}</h2><ul>{lis}</ul></div>'
        state = ("" if self.launched else
                 '<p class="foot-state" data-prelaunch><b>Pre-launch.</b> The QUBIQOIN Network has not launched. No QBQ exists yet.</p>')
        return f"""<footer class="site-foot">
  <div class="wrap">
    <div class="foot-top">
      <div class="foot-brand">
        <img class="only-light" src="/assets/brand/qubiqoin-wordmark-light.svg" alt="QUBIQOIN" width="130" height="32" loading="lazy">
        <img class="only-dark" src="/assets/brand/qubiqoin-wordmark-dark.svg" alt="QUBIQOIN" width="130" height="32" loading="lazy">
        <p>Open money. Built to endure.</p>
        {state}
        <p><a href="{P.REPO}" rel="noopener">Source code on GitHub</a></p>
      </div>
      <nav class="foot-cols" aria-label="Site map">{cols}</nav>
    </div>
    <div class="foot-legal">
      <p>QUBIQOIN is derived from Genoryn Krypton (<a href="{P.UPSTREAM}" rel="noopener">{P.UPSTREAM}</a>). Licensed under MIT OR Apache-2.0.</p>
      <p>Internally reviewed, not independently audited. Nothing on this site is investment advice. This site sets no cookies and uses no analytics.</p>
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
        if BRAND_KIT.is_file():
            kit = (f'<p><a class="btn btn-primary" href="/brand/qubiqoin-brand-kit.zip" download>{ic("download")}Download the brand kit (zip, '
                   f'{size_text(BRAND_KIT.stat().st_size)})</a></p>')
        else:
            kit = ('<p class="muted">The brand-kit archive has not been built for this version of the site. '
                   'Every file is available individually below.</p>')
        png_block = f'<h3 class="t-h3">PNG files</h3><ul class="file-list">{rows}</ul>' if rows else ""
        return f'{kit}<h3 class="t-h3">SVG files</h3><div class="brand-grid">{cards}</div>{png_block}'

    def docs_nav(self, site, current):
        items = ""
        for key in P.DOCS_ORDER:
            p = P.get("org", key)
            cur = ' aria-current="page"' if current == key else ""
            soon = ' <span class="soon">with first release</span>' if p["stub"] else ""
            items += f'<li><a href="{self.site_base(site, "org")}{p["path"]}"{cur}>{html.escape(p["crumb"])}</a>{soon}</li>'
        return f'<nav class="docs-nav" aria-label="Documentation pages"><a class="docs-nav-home" href="{self.site_base(site, "org")}/docs/">Documentation</a><ul>{items}</ul></nav>'

    def docs_index(self, site):
        ready, stubs = "", ""
        for key in P.DOCS_ORDER:
            p = P.get("org", key)
            card = (f'<a class="glass doc-card" href="{self.site_base(site, "org")}{p["path"]}"><h3 class="t-h3">{html.escape(p["crumb"])}</h3>'
                    f'<p>{html.escape(p["lead"] or p["desc"])}</p></a>')
            if p["stub"]:
                stubs += f'<li><a href="{self.site_base(site, "org")}{p["path"]}">{html.escape(p["crumb"])}</a><span class="muted">{html.escape(p["lead"])}</span></li>'
            else:
                ready += card
        return (f'<div class="grid cols-3 docs-cards">{ready}</div>'
                f'<h2 class="t-h2" id="with-first-release">Published with the first release</h2>'
                '<p class="t-small">These guides depend on the released software: file names, screens, flags and measured '
                'requirements. They are not written from guesses, so each one is a short, honest placeholder until then.</p>'
                f'<ul class="stub-list glass">{stubs}</ul>')

    def api_doc(self, site):
        if not API_MD.is_file():
            fail("docs/spec/api.md is missing; /docs/api/ is rendered from it")
        org = self.site_base(site, "org")

        def link(href):
            return href

        body = md.render(API_MD.read_text(encoding="utf-8"), link=link, base_level=1)
        body = body.replace("<code>docs/integration/exchanges.md</code>",
                            f'<a href="{org}/docs/integration/exchanges/">the exchange integration guide</a>')
        intro = ('<div class="notice">' + ic("info") + '<div><b>Draft.</b> This page is rendered from <code>docs/spec/api.md</code> in the '
                 f'<a href="{P.REPO}">repository</a>, word for word. In this reference a &ldquo;node&rdquo; is a DNA (full node): '
                 'DNA is what QUBIQOIN Network calls a node. The swap board routes are specified with the swap module.</div></div>')
        return intro + body

    def stub_doc(self, site, page):
        org, com = self.site_base(site, "org"), self.site_base(site, "com")
        related = {
            "doc-install": [("Download", org + "/download/"), ("Get started", org + "/start/")],
            "doc-wallet-handbook": [("Wallet", org + "/wallet/"), ("Post-quantum security", org + "/docs/post-quantum-security/"), ("Q-ID", org + "/docs/q-id/")],
            "doc-miner-reference": [("How mining rewards work", org + "/docs/mining/how-rewards-work/"), ("Mining calculator", com + "/mining/")],
            "doc-run-dna": [("DNA (full node) types", org + "/docs/dna/"), ("API reference", org + "/docs/api/")],
        }[page["key"]]
        links = "".join(f'<li><a href="{h}">{html.escape(t)}</a></li>' for t, h in related)
        dna = "<p>DNA is what QUBIQOIN Network calls a node.</p>" if "DNA" in page["h1"] + (page["lead"] or "") + " ".join(t for t, _ in related) else ""
        return ('<div class="notice warn" role="note">' + ic("info") + f'<div><b>{html.escape(P.STUB_NOTE)}</b> '
                'It is not written yet, on purpose: its content has to match the released software exactly. '
                'Until then this page is not listed in the sitemap.</div></div>'
                f'{dna}<h2 id="today">What you can read today</h2><ul>{links}</ul>')

    # ---- one page

    def content(self, site, page):
        src = page["src"]
        if src == "@api":
            return self.doc_layout(site, page, self.api_doc(site))
        if src == "@stub":
            return self.doc_layout(site, page, self.stub_doc(site, page))
        if src.endswith(".md"):
            text = self.fill((ROOT / "docs" / src).read_text(encoding="utf-8"), site, markdown=True)
            return self.doc_layout(site, page, md.render(text, base_level=1))
        extra = {}
        text = (ROOT / "pages" / src).read_text(encoding="utf-8")
        if "{{faq}}" in text:
            extra["faq"] = self.faq_html(site)
        if "{{brand_files}}" in text:
            extra["brand_files"] = self.brand_html()
        if "{{downloads}}" in text:
            extra["downloads"] = downloads_html(self.release)
        if "{{docs_index}}" in text:
            extra["docs_index"] = self.docs_index(site)
        if "{{release_line}}" in text:
            extra["release_line"] = (f'Current release: <b class="tnum">{html.escape(self.release["version"])}</b>.' if self.release
                                     else "No release has been published yet.")
        return self.fill(text, site, extra)

    def doc_layout(self, site, page, body):
        e = html.escape
        org = self.site_base(site, "org")
        notice = ("" if self.launched else
                  '<div class="notice" data-prelaunch>' + ic("info") + '<div><b>Pre-launch.</b> The network has not launched. This page '
                  'describes the rules of the draft specification, which is not frozen until genesis.</div></div>')
        if page["stub"]:
            notice = ""
        return f"""<div class="wrap docs-layout">
  <aside class="docs-side">{self.docs_nav(site, page['key'])}</aside>
  <article class="prose docs-body">
    <nav class="crumbs" aria-label="Breadcrumb"><a href="/">Home</a><span aria-hidden="true">/</span><a href="{org}/docs/">Documentation</a><span aria-hidden="true">/</span><span aria-current="page">{e(page['crumb'])}</span></nav>
    <h1 class="t-h1">{e(page['h1'])}</h1>
    <p class="t-lead">{e(page['lead'] or '')}</p>
    {notice}
    {body}
  </article>
</div>"""

    def lastmod(self, page):
        src = page["src"]
        f = API_MD if src == "@api" else ROOT / "pages.py" if src == "@stub" else (ROOT / "docs" / src if src.endswith(".md") else ROOT / "pages" / src)
        files = [f] + ([ROOT / "faq.py"] if page["key"] == "faq" else [])
        t = max(x.stat().st_mtime for x in files if x.exists())
        return datetime.datetime.fromtimestamp(t, datetime.timezone.utc).date().isoformat()

    def csp(self):
        connect = "'self'" + ("" if self.api_origin in ("",) else " " + self.api_origin)
        return ("default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; "
                f"connect-src {connect}; manifest-src 'self'; base-uri 'none'; form-action 'self'")

    def render(self, site, page):
        ctx = {"og_image": "/assets/icons/og-image.png",
               "twitter_image": "/assets/icons/twitter-card.png" if (DESIGN / "icons" / "twitter-card.png").is_file() else "/assets/icons/og-image.png",
               "theme_color": self.colors["background"], "lastmod": self.lastmod, "release": self.release,
               "faq_pairs": self.faq_pairs(site), "plain": lambda a: html.unescape(re.sub(r"<[^>]+>", "", a))}
        scripts = "\n".join(f'<script type="module" src="/s/{s}"></script>' for s in page["scripts"])
        preload = "\n".join(f'<link rel="preload" href="/assets/fonts/{f}" as="font" type="font/woff2" crossorigin>'
                            for f in ("space-grotesk-700.woff2", "inter-400.woff2") if (DESIGN / "fonts" / f).is_file())
        prelaunch_band = ("" if self.launched or page["hidden"] else
                          '<div class="prelaunch-band" data-prelaunch role="status"><div class="wrap">' + ic("info") +
                          '<span><b>Pre-launch.</b> The QUBIQOIN Network has not launched yet.<span class="band-more"> Nothing can be mined, bought or sold today.</span></span></div></div>')
        out = self.base
        for k, v in {
            "csp": html.escape(self.csp(), quote=True), "title": html.escape(page["title"]),
            "description": html.escape(page["desc"], quote=True), "seo": seo.head(page, ctx), "preload": preload,
            "page_scripts": scripts, "site": site, "key": page["key"], "loader": self.loader, "sprite": sprite(),
            "header": self.header(site, page), "prelaunch_band": prelaunch_band, "content": self.content(site, page),
            "footer": self.footer(site), "launch_state": "launched" if self.launched else "prelaunch",
        }.items():
            out = out.replace("<!--" + k + "-->", v)
        return out

    # ---- assets and versions

    def copy_assets(self, site):
        dest = self.out / site
        shutil.copytree(DESIGN, dest / "assets")
        shutil.copytree(ROOT / "shared", dest / "s")
        (dest / "data").mkdir()
        shutil.copy(ROOT / "data" / "devices.json", dest / "data" / "devices.json")
        shutil.copy(DESIGN / "icons" / "favicon.ico", dest / "favicon.ico")
        if site == "com" and BRAND_KIT.is_file():
            (dest / "brand").mkdir(exist_ok=True)
            shutil.copy(BRAND_KIT, dest / "brand" / "qubiqoin-brand-kit.zip")

    def config_js(self, site, version):
        cfg = {"api": self.api, "launched": self.launched, "site": site, "sites": self.links,
               "canonical": {k: v["url"] for k, v in P.SITES.items()}, "version": version}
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
            return f'{m.group(1)}"{path}?v={v}"' if v else m.group(0)

        return re.sub(r'((?:href|src)=)"(/(?:assets|s|data)/[^"?#]+|/config\.js|/favicon\.ico)"', sub, text)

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
            for page in P.by_site(site):
                text = self.add_versions(self.render(site, page), graph, versions)
                if page["path"].endswith(".html"):
                    target = dest / page["path"].lstrip("/")
                else:
                    target = dest / page["path"].strip("/") / "index.html"
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_text(text, encoding="utf-8", newline="\n")
            ctx = {"lastmod": self.lastmod}
            (dest / "sitemap.xml").write_text(seo.sitemap(site, ctx), encoding="utf-8", newline="\n")
            (dest / "robots.txt").write_text(seo.robots(site), encoding="utf-8", newline="\n")
            (dest / "llms.txt").write_text(seo.llms(site, self.launched, self.release), encoding="utf-8", newline="\n")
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
    args = ap.parse_args(argv)
    if args.indexnow and not re.fullmatch(r"[A-Za-z0-9-]{8,128}", args.indexnow):
        fail("--indexnow: the key must be 8 to 128 letters, digits or dashes")
    Build(args).run()


if __name__ == "__main__":
    main()
