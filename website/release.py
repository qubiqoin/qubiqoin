"""The release manifest, as the download page reads it. Python standard library only.

A QUBIQOIN release is described by ONE file: the canonical binary manifest of
docs/spec/releases-and-upgrades.md (section 3), published with a detached signature that is
valid only if both ML-DSA-87 and SLH-DSA-SHAKE-256s verify. The websites list downloads from
that file and from nothing else.

This module
  * verifies the signature by running the project's own tool (apps/qubiqoin-release):
        qubiqoin-release verify --public <key> --manifest <file> --sig <file>
    Python's standard library has no ML-DSA or SLH-DSA, so the check is delegated to the tool
    that defines it. As in the wallet's updater, no byte of the manifest is interpreted before
    the signature has verified;
  * parses the manifest strictly: every rule of section 3 is enforced, and a manifest that
    breaks one is refused even with a valid signature;
  * builds the download addresses from signed fields only (version and file name), never from
    a URL found anywhere else.

encode() exists for fixtures and tests; a real manifest is written by `qubiqoin-release manifest`.
"""
import datetime
import hashlib
import pathlib
import re
import struct
import subprocess

MAGIC = b"QBQMANIF"
MAX_BYTES = 16384
MAX_ASSET_BYTES = 536_870_912
NETWORKS = {1: "mainnet", 2: "testnet", 3: "devnet"}
# platform value -> (operating system group, platform name of the specification, what the file is)
PLATFORMS = {
    1: ("windows", "windows-x64-setup", "Windows installer"),
    2: ("windows", "windows-x64-portable", "Windows portable archive"),
    3: ("linux", "linux-x64-deb", "Linux package (.deb)"),
    4: ("linux", "linux-x64-tar", "Linux archive (.tar.gz)"),
    5: ("hiveos", "hiveos-x64", "Hive OS miner package"),
}
OS_NAMES = {"windows": "Windows", "linux": "Linux", "hiveos": "Hive OS"}
REPO = "https://github.com/qubiqoin/qubiqoin"
SIGNATURE_BYTES = 34419
KEY_BUNDLE_BYTES = 2657

_DEVICE = re.compile(r"^(CON|PRN|AUX|NUL|COM[0-9]|LPT[0-9])(\..*)?$", re.I)
_NUM = r"(?:0|[1-9][0-9]{0,8})"
_PRE = r"(?:(?:0|[1-9][0-9]{0,8})|[0-9]*[A-Za-z-][0-9A-Za-z-]*)"
_VERSION = re.compile(rf"^{_NUM}\.{_NUM}\.{_NUM}(?:-{_PRE}(?:\.{_PRE})*)?$")


class ManifestError(ValueError):
    pass


def version_ok(text):
    """A canonical version text (section 5): SemVer 2.0.0 without build metadata, ASCII, at most 64 bytes."""
    return isinstance(text, str) and len(text.encode("utf-8")) <= 64 and bool(_VERSION.fullmatch(text))


def version_key(text):
    """Order of versions: numbers as numbers; a pre-release is older than the same version without one."""
    core, _, pre = text.partition("-")
    nums = tuple(int(x) for x in core.split("."))
    if not pre:
        return nums, (1,)
    ids = tuple((0, int(p), "") if p.isdigit() else (1, 0, p) for p in pre.split("."))
    return nums, (0, ids)


def name_ok(name):
    """A plain file name (section 4)."""
    return (isinstance(name, str) and 1 <= len(name) <= 128 and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._+-]*", name) is not None
            and not name.endswith(".") and ".." not in name and not _DEVICE.match(name))


def url_ok(url):
    """The URL rules of section 6, as far as they apply to a stored address."""
    if not isinstance(url, str) or not 1 <= len(url.encode("utf-8")) <= 512 or not url.isascii():
        return False
    m = re.fullmatch(r"https://([a-z0-9.-]+)(/[^\s\\#]*)?", url)
    if not m or "@" in url or "%2e" in url.lower() or "%2f" in url.lower() or "%5c" in url.lower():
        return False
    path = m.group(2) or ""
    return all(seg not in ("", ".", "..") for seg in (path.split("/")[1:] if path else []))


class _Reader:
    def __init__(self, data):
        self.data, self.at = data, 0

    def take(self, n):
        if self.at + n > len(self.data):
            raise ManifestError("truncated manifest")
        out = self.data[self.at:self.at + n]
        self.at += n
        return out

    def u8(self):
        return self.take(1)[0]

    def u16(self):
        return struct.unpack("<H", self.take(2))[0]

    def u64(self):
        return struct.unpack("<Q", self.take(8))[0]

    def text(self, prefix):
        n = self.u8() if prefix == 1 else self.u16()
        try:
            return self.take(n).decode("utf-8")
        except UnicodeDecodeError:
            raise ManifestError("text is not UTF-8") from None


def parse(data):
    """The manifest as a dict, or ManifestError. Strict: exactly one byte string is valid for a release."""
    if len(data) > MAX_BYTES:
        raise ManifestError("manifest is longer than 16384 bytes")
    r = _Reader(data)
    if r.take(8) != MAGIC:
        raise ManifestError("not a release manifest (wrong magic)")
    if r.u16() != 1:
        raise ManifestError("unknown manifest format version")
    if r.text(1) != "qubiqoin":
        raise ManifestError("manifest of another project")
    network = r.u8()
    if network not in NETWORKS:
        raise ManifestError("unknown network")
    version, min_supported = r.text(1), r.text(1)
    if not version_ok(version) or not version_ok(min_supported):
        raise ManifestError("version is not a canonical version text")
    if version_key(min_supported) > version_key(version):
        raise ManifestError("min_supported is newer than version")
    sequence, created, mandatory = r.u64(), r.u64(), r.u8()
    if sequence < 1:
        raise ManifestError("sequence must be at least 1")
    if mandatory not in (0, 1):
        raise ManifestError("mandatory must be 0 or 1")
    notes_url = r.text(2)
    if not url_ok(notes_url):
        raise ManifestError("notes_url breaks the URL rules")
    count = r.u8()
    if not 1 <= count <= 16:
        raise ManifestError("asset count must be 1 to 16")
    assets, last, names = [], 0, set()
    for _ in range(count):
        platform = r.u8()
        if platform not in PLATFORMS:
            raise ManifestError("unknown platform")
        if platform <= last:
            raise ManifestError("assets are not in strictly ascending platform order")
        last = platform
        name = r.text(1)
        if not name_ok(name):
            raise ManifestError("an asset name is not a plain file name")
        if version not in name:
            raise ManifestError("an asset name does not contain the version")
        if name.lower() in names:
            raise ManifestError("two assets have the same name")
        names.add(name.lower())
        length = r.u64()
        if not 1 <= length <= MAX_ASSET_BYTES:
            raise ManifestError("an asset length is out of range")
        assets.append({"platform": platform, "name": name, "length": length, "sha256": r.take(32).hex(), "sha3_256": r.take(32).hex()})
    if r.at != len(data):
        raise ManifestError("bytes after the last asset")
    try:
        date = datetime.datetime.fromtimestamp(created, datetime.timezone.utc).date().isoformat()
    except (OverflowError, OSError, ValueError):
        raise ManifestError("created is not a time") from None
    return {"network": NETWORKS[network], "version": version, "min_supported": min_supported, "sequence": sequence, "created": created,
            "date": date, "mandatory": bool(mandatory), "notes_url": notes_url, "assets": assets}


def encode(m):
    """The canonical bytes of a manifest dict (the inverse of parse). For fixtures and tests."""
    def text(s, prefix):
        b = s.encode("utf-8")
        return (bytes([len(b)]) if prefix == 1 else struct.pack("<H", len(b))) + b

    network = {v: k for k, v in NETWORKS.items()}[m["network"]]
    out = MAGIC + struct.pack("<H", 1) + text("qubiqoin", 1) + bytes([network]) + text(m["version"], 1) + text(m["min_supported"], 1)
    out += struct.pack("<QQ", m["sequence"], m["created"]) + bytes([1 if m["mandatory"] else 0]) + text(m["notes_url"], 2) + bytes([len(m["assets"])])
    for a in m["assets"]:
        out += bytes([a["platform"]]) + text(a["name"], 1) + struct.pack("<Q", a["length"]) + bytes.fromhex(a["sha256"]) + bytes.fromhex(a["sha3_256"])
    return out


def asset_url(version, name):
    """Where a file is downloaded from: built from the signed version and the signed name only."""
    return f"{REPO}/releases/download/v{version}/{name}"


def notes_url(version):
    return f"{REPO}/releases/tag/v{version}"


def manifest_urls(version, network):
    base = f"{REPO}/releases/download/v{version}/qubiqoin-{network}.manifest"
    return base, base + ".sig"


def fingerprint(public_key_file):
    """SHA3-256 of the 2657-byte key bundle (section 2). The file holds the bundle in lower-case hex."""
    text = pathlib.Path(public_key_file).read_text(encoding="utf-8").strip()
    if not re.fullmatch(r"[0-9a-f]{%d}" % (KEY_BUNDLE_BYTES * 2), text):
        raise ManifestError("the release public key file is not 5314 lower-case hexadecimal digits")
    return hashlib.sha3_256(bytes.fromhex(text)).hexdigest()


def find_tool(repo_root):
    """The built release tool, or None."""
    for profile in ("release", "debug"):
        for name in ("qubiqoin-release.exe", "qubiqoin-release"):
            p = pathlib.Path(repo_root) / "target" / profile / name
            if p.is_file():
                return p
    return None


def verify(tool, public_key_file, manifest_file, signature_file):
    """Runs `qubiqoin-release verify`. Raises ManifestError unless the tool exits with status 0."""
    sig = pathlib.Path(signature_file)
    if not sig.is_file() or sig.stat().st_size != SIGNATURE_BYTES:
        raise ManifestError(f"the signature file must exist and be exactly {SIGNATURE_BYTES} bytes: {sig}")
    r = subprocess.run([str(tool), "verify", "--public", str(public_key_file), "--manifest", str(manifest_file), "--sig", str(sig)],
                       capture_output=True, text=True, timeout=120)
    if r.returncode != 0:
        raise ManifestError("the release signature does not verify: " + (r.stderr.strip() or r.stdout.strip() or f"exit status {r.returncode}"))
    return (r.stdout or "").strip()
