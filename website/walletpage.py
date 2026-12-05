"""The parts of the wallet page (qubiqoin.org/wallet/) that depend on the release manifest.

build.py calls blocks() when the page source names {{wallet_downloads}}. Everything here is
read from the verified manifest the download page lists (release.py), never typed by hand:
version, date, file names, sizes, SHA-256 checksums, download addresses and the release key
fingerprint. Without a manifest the page names no version, no file and no checksum, and
says that nothing has been published; an unverified preview manifest carries the same red
notice as on the download page.
"""
import html

import release as R
from icons import ic, os_logo

# The file a platform's main button downloads, and the one offered next to it.
MAIN = {"windows": 1, "linux": 3, "hiveos": 5}
WHAT = {
    "windows": "The desktop wallet with its own DNA (full node), the miner, the command-line wallet and the wallet daemon.",
    "linux": "The DNA (full node) and the miner as systemd services, with signed automatic updates. No desktop wallet.",
    "hiveos": "The miner as a Hive OS custom-miner package for mining rigs. It mines to an address and holds no key.",
}
SUITS = {"windows": "64-bit (x64)", "linux": "x86_64, glibc 2.34 or later", "hiveos": "rigs on Ubuntu 20.04 or later"}
BUTTON = {1: "Download the installer", 2: "Portable archive", 3: "Download the .deb", 4: "Archive for other systems", 5: "Download for Hive OS"}
GUIDE = {"windows": ("#install-windows", "Install on Windows"), "linux": ("#install-linux", "Install on Linux"),
         "hiveos": ("#hiveos", "Mining rigs on Hive OS")}
# Names used in the instructions while no release exists: the patterns of docs/spec/releases-and-upgrades.md.
PATTERN = {1: "QUBIQOIN-<version>-windows-x64-setup.exe", 2: "QUBIQOIN-<version>-windows-x64-portable.zip",
           3: "qubiqoin_<version>_amd64.deb", 4: "qubiqoin-<version>-linux-x86_64.tar.gz", 5: "qubiqoin-<version>-hiveos-x64.tar.gz"}


def _hashbox(hid, value, label="SHA-256"):
    e = html.escape
    return (f'<div class="hashbox"><span class="t-caption">{e(label)}</span><span class="hash" id="{hid}">{e(value)}</span>'
            f'<button class="btn btn-sm" type="button" data-copy="#{hid}">{ic("copy")}<span data-copy-label>Copy</span>'
            f'<span class="sr-only"> the {e(label)} checksum</span></button></div>')


def _file(asset, version, size_text, main):
    e = html.escape
    label = R.PLATFORMS[asset["platform"]][2]
    size = size_text(asset["length"])
    url = R.asset_url(version, asset["name"])
    cls = "btn btn-primary btn-lg" if main else "btn"
    return ('<div class="wl-file">'
            f'<a class="{cls} wl-get" href="{e(url)}" rel="noopener">{ic("download")}<span>{e(BUTTON[asset["platform"]])}'
            f'<span class="sr-only">: {e(label)}, {e(asset["name"])}</span></span><span class="wl-size">{e(size)}</span></a>'
            f'<p class="wl-name"><span class="mono">{e(asset["name"])}</span><span class="muted">{asset["length"]:,} bytes</span></p>'
            + _hashbox(f"wl-sum-{asset['platform']}", asset["sha256"]) + '</div>')


def downloads(release, size_text):
    """Three cards, Windows, Linux and Hive OS, each with its logo, its files, sizes and SHA-256."""
    e = html.escape
    out = []
    if release and not release["verified"]:
        out.append('<div class="notice bad wl-wide" role="status">' + ic("warn") + '<div><b>Unverified preview. This is not a release.</b> '
                   'This page was built from a manifest whose signature was not checked, to preview the layout. Do not download anything from it.</div></div>')
    for key, name in R.OS_NAMES.items():
        head = (f'<div class="wl-os-head"><span class="wl-os-logo">{os_logo(key)}</span><div>'
                f'<h3 class="t-h3" id="wl-os-{key}">{e(name)}</h3><p class="t-caption">{e(SUITS[key])}</p></div></div>')
        body = f'<p class="wl-what">{e(WHAT[key])}</p>'
        if not release:
            body += '<p><span class="pill">Not published yet</span></p><p class="muted">No release has been signed, so there is no file to download.</p>'
        else:
            files = sorted((a for a in release["assets"] if R.PLATFORMS[a["platform"]][0] == key),
                           key=lambda a: a["platform"] != MAIN[key])
            if not files:
                body += '<p class="muted">No file for this platform in this release.</p>'
            for i, a in enumerate(files):
                body += _file(a, release["version"], size_text, main=i == 0)
        href, text = GUIDE[key]
        body += f'<a class="more wl-guide" href="{href}">{e(text)}{ic("arrow")}</a>'
        out.append(f'<section class="glass wl-os" aria-labelledby="wl-os-{key}">{head}{body}</section>')
    return "\n".join(out)


def cta(release, size_text):
    """The buttons of the hero: the Windows installer itself, and the way to the other platforms."""
    e = html.escape
    others = f'<a class="btn btn-lg" href="#download">{os_logo("linux")}{os_logo("hiveos")}Linux and Hive OS</a>'
    setup = next((a for a in release["assets"] if a["platform"] == 1), None) if release else None
    if not setup:
        return f'<a class="btn btn-primary btn-lg" href="/download/">{ic("download")}Downloads</a>{others}'
    return (f'<a class="btn btn-primary btn-lg" href="{e(R.asset_url(release["version"], setup["name"]))}" rel="noopener">{os_logo("windows")}'
            f'Download for Windows<span class="wl-size">{e(size_text(setup["length"]))}</span>'
            f'<span class="sr-only">: {e(setup["name"])}</span></a>{others}')


def release_line(release):
    e = html.escape
    if not release:
        return '<b>No release has been published yet.</b> The buttons below appear when the first signed release exists.'
    line = (f'Version <b class="tnum">{e(release["version"])}</b>, published {e(release["date"])}, '
            f'listed from the signed release manifest, with the size and SHA-256 of every file <a href="#download">below</a>. '
            f'<a href="{e(R.notes_url(release["version"]))}" rel="noopener">Release notes on GitHub</a>.')
    if release["mandatory"]:
        line += ' <b>This release is marked mandatory.</b>'
    return line


def fingerprint(release):
    if release and release["fingerprint"]:
        return _hashbox("wl-relkey", release["fingerprint"], "Release key fingerprint")
    return '<p class="muted">The fingerprint of the release key is shown here with the first signed release.</p>'


def verify_command(release):
    """The command of the verification step, with the real names of this release."""
    finger = release["fingerprint"] if release and release["fingerprint"] else "<the fingerprint above>"
    setup = name(release, 1)
    return ("qubiqoin-release verify --public release-keys/production.pub \\\n"
            f"  --expect-fingerprint {finger} \\\n"
            f"  --manifest qubiqoin-mainnet.manifest --sig qubiqoin-mainnet.manifest.sig \\\n"
            f"  --asset {setup}")


def name(release, platform):
    if release:
        for a in release["assets"]:
            if a["platform"] == platform:
                return a["name"]
    return PATTERN[platform]


def manifest_links(release):
    if not release:
        return "The manifest and its signature are published with each release, next to its files."
    e = html.escape
    manifest, signature = R.manifest_urls(release["version"], release["network"])
    return (f'Download <a href="{e(manifest)}" rel="noopener">the manifest</a> and <a href="{e(signature)}" rel="noopener">its signature</a> '
            f'of release {e(release["version"])}.')


def blocks(release, c, size_text):
    """The template values of the wallet page."""
    e = html.escape
    return {
        "wallet_downloads": downloads(release, size_text),
        "wallet_release": release_line(release),
        "wallet_cta": cta(release if release and release["verified"] else None, size_text),
        "wallet_fingerprint": fingerprint(release),
        "wallet_verify": e(verify_command(release)),
        "wallet_manifest": manifest_links(release),
        "wallet_unpublished": ("" if release else
                               '<div class="notice warn" role="status">' + ic("info") + '<div><b>No release has been published yet.</b> '
                               'This page describes the wallet of the first release. Its files, sizes and checksums appear here, '
                               'and on the download page, once a signed release manifest exists.</div></div>'),
        "setup_name": e(name(release, 1)), "portable_name": e(name(release, 2)), "deb_name": e(name(release, 3)),
        "tar_name": e(name(release, 4)), "hive_name": e(name(release, 5)),
        "tar_dir": e(name(release, 4)[:-len(".tar.gz")]),
        "max_inputs": f"{c['tx_bytes'] // c['auth_bytes']:,}",
        # port numbers are written without a thousands separator
        "p2p_port": str(c["p2p_port"]["mainnet"]), "api_port": str(c["api_port"]["mainnet"]),
    }
