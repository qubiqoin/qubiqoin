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
FORMAT_VERSION = 4              # what `qubiqoin-release manifest` writes: format 3 and a rollout
FORMAT_VERSIONS = (3, 4)        # format 3 (no rollout) is still read
ROLLOUT_ALL = 10_000            # shares are installations per ten thousand
MAX_ROLLOUT_STEPS = 8
MAX_BYTES = 16384
MAX_ASSET_BYTES = 536_870_912
MIN_LIFETIME = 3600            # one hour
MAX_LIFETIME = 7_776_000       # 90 days
DEFAULT_LIFETIME = 2_592_000   # 30 days, what `qubiqoin-release manifest` writes by default
U64_MAX = (1 << 64) - 1
NETWORKS = {1: "mainnet", 2: "testnet", 3: "devnet"}
PRODUCTS = {1: "wallet"}
CHANNELS = {1: "stable", 2: "beta"}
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


def name_carries_version(name, version):
    """Section 4: the version is a delimited part of the name (manifest::name_carries_version)."""
    at = name.find(version)
    while at >= 0:
        before = at == 0 or name[at - 1] in "-_"
        rest = name[at + len(version):]
        after = (rest == "" or rest.startswith("_")
                 or (len(rest) > 1 and rest[0] == "." and not rest[1].isdigit())
                 or any(rest.startswith("-" + os) for os in ("windows", "linux", "hiveos")))
        if before and after:
            return True
        at = name.find(version, at + 1)
    return False


def _host_ok(host):
    """Lower-case letters, digits and hyphens in dot-separated labels; no label is empty or starts or ends with a hyphen."""
    return (0 < len(host) <= 253 and
            all(0 < len(label) <= 63 and not label.startswith("-") and not label.endswith("-")
                and re.fullmatch(r"[a-z0-9-]+", label) is not None for label in host.split(".")))


def _path_ok(path):
    """No segment is empty, "." or ".."; a percent escape is two hexadecimal digits and hides no dot, slash,
    backslash or control character."""
    if path == "/":
        return True
    if not path.startswith("/"):
        return False
    for segment in path[1:].split("/"):
        if segment in ("", ".", ".."):
            return False
        i = 0
        while i < len(segment):
            if segment[i] == "%":
                pair = segment[i + 1:i + 3]
                if len(pair) != 2 or re.fullmatch(r"[0-9A-Fa-f]{2}", pair) is None:
                    return False
                value = int(pair, 16)
                if value < 0x20 or value == 0x7F or value in (0x2E, 0x2F, 0x5C):
                    return False
                i += 3
            else:
                i += 1
    return True


def url_ok(url):
    """The URL rule of the updater, HttpsUrl::parse in crates/qubiqoin-update/src/url.rs, step for step, with the
    512-byte limit of the notes_url field. The two must accept exactly the same texts: a manifest has one meaning
    only if every parser reads it alike (website/tests/audit_release_parity.py compares them, finding QBQ-S-17)."""
    if not isinstance(url, str) or not 1 <= len(url.encode("utf-8")) <= 512:
        return False
    if not all(0x21 <= ord(ch) <= 0x7E for ch in url) or "\\" in url or "#" in url:
        return False
    if not url.startswith("https://"):
        return False
    rest = url[len("https://"):]
    cut = min((i for i in (rest.find("/"), rest.find("?")) if i >= 0), default=len(rest))
    authority, tail = rest[:cut], rest[cut:]
    if "@" in authority:
        return False
    host, colon, port = authority.partition(":")
    if not _host_ok(host):
        return False
    if colon and (re.fullmatch(r"[1-9][0-9]{0,4}", port) is None or int(port) > 65535):
        return False
    path = tail.partition("?")[0]       # the query is not interpreted: only the character rule above applies to it
    return _path_ok(path or "/")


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

    def u32(self):
        return struct.unpack("<I", self.take(4))[0]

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
    fmt = r.u16()
    if fmt not in FORMAT_VERSIONS:
        raise ManifestError("unknown manifest format version")
    if r.text(1) != "qubiqoin":
        raise ManifestError("manifest of another project")
    network = r.u8()
    if network not in NETWORKS:
        raise ManifestError("unknown network")
    product = r.u8()
    if product not in PRODUCTS:
        raise ManifestError("unknown product")
    channel = r.u8()
    if channel not in CHANNELS:
        raise ManifestError("unknown channel")
    version, min_supported = r.text(1), r.text(1)
    if not version_ok(version) or not version_ok(min_supported):
        raise ManifestError("version is not a canonical version text")
    if channel != (2 if "-" in version else 1):
        raise ManifestError("the channel does not agree with the version")
    if version_key(min_supported) > version_key(version):
        raise ManifestError("min_supported is newer than version")
    sequence, created, lifetime, mandatory = r.u64(), r.u64(), r.u32(), r.u8()
    if sequence < 1:
        raise ManifestError("sequence must be at least 1")
    if not MIN_LIFETIME <= lifetime <= MAX_LIFETIME:
        raise ManifestError("lifetime must be one hour to 90 days")
    if created + lifetime > U64_MAX:
        raise ManifestError("created + lifetime does not fit in 64 bits")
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
        if not name_carries_version(name, version):
            raise ManifestError("an asset name does not contain the version")
        if name.lower() in names:
            raise ManifestError("two assets have the same name")
        names.add(name.lower())
        length = r.u64()
        if not 1 <= length <= MAX_ASSET_BYTES:
            raise ManifestError("an asset length is out of range")
        assets.append({"platform": platform, "name": name, "length": length, "sha256": r.take(32).hex(), "sha3_256": r.take(32).hex()})
    rollout = _read_rollout(r, created + lifetime) if fmt == 4 else None
    if r.at != len(data):
        raise ManifestError("bytes after the last field")
    try:
        date = datetime.datetime.fromtimestamp(created, datetime.timezone.utc).date().isoformat()
        expires_date = datetime.datetime.fromtimestamp(created + lifetime, datetime.timezone.utc).date().isoformat()
    except (OverflowError, OSError, ValueError):
        raise ManifestError("created is not a time") from None
    return {"network": NETWORKS[network], "product": PRODUCTS[product], "channel": CHANNELS[channel], "version": version,
            "min_supported": min_supported, "sequence": sequence, "created": created, "lifetime": lifetime,
            "expires": created + lifetime, "date": date, "expires_date": expires_date, "mandatory": bool(mandatory),
            "notes_url": notes_url, "assets": assets, "format": fmt, "rollout": rollout}


def _read_rollout(r, expires):
    """Format 4: the rollout after the last asset (section 3 of the specification)."""
    state = r.u8()
    if state == 2:
        return {"state": "halted"}
    if state != 1:
        raise ManifestError("unknown rollout state")
    start, count = r.u64(), r.u8()
    if not 1 <= count <= MAX_ROLLOUT_STEPS:
        raise ManifestError("a staged rollout has 1 to 8 steps")
    steps = [(r.u32(), r.u16()) for _ in range(count)]
    for i, (offset, share) in enumerate(steps):
        if not 1 <= share <= ROLLOUT_ALL:
            raise ManifestError("a rollout share is 1 to 10000")
        if offset > MAX_LIFETIME:
            raise ManifestError("a rollout offset is at most 90 days")
        if i and (steps[i - 1][0] >= offset or steps[i - 1][1] >= share):
            raise ManifestError("rollout steps are not strictly ascending")
    if start > expires:
        raise ManifestError("the rollout starts after the manifest expires")
    return {"state": "staged", "start": start, "steps": steps}


def encode(m):
    """The canonical bytes of a manifest dict (the inverse of parse). For fixtures and tests."""
    def text(s, prefix):
        b = s.encode("utf-8")
        return (bytes([len(b)]) if prefix == 1 else struct.pack("<H", len(b))) + b

    network = {v: k for k, v in NETWORKS.items()}[m["network"]]
    product = {v: k for k, v in PRODUCTS.items()}[m.get("product", "wallet")]
    channel = {v: k for k, v in CHANNELS.items()}[m.get("channel", "beta" if "-" in m["version"] else "stable")]
    rollout = m.get("rollout")
    out = (MAGIC + struct.pack("<H", 4 if rollout else 3) + text("qubiqoin", 1) + bytes([network, product, channel])
           + text(m["version"], 1) + text(m["min_supported"], 1))
    out += (struct.pack("<QQI", m["sequence"], m["created"], m.get("lifetime", DEFAULT_LIFETIME))
            + bytes([1 if m["mandatory"] else 0]) + text(m["notes_url"], 2) + bytes([len(m["assets"])]))
    for a in m["assets"]:
        out += bytes([a["platform"]]) + text(a["name"], 1) + struct.pack("<Q", a["length"]) + bytes.fromhex(a["sha256"]) + bytes.fromhex(a["sha3_256"])
    if rollout and rollout["state"] == "halted":
        out += bytes([2])
    elif rollout:
        out += bytes([1]) + struct.pack("<QB", rollout["start"], len(rollout["steps"]))
        out += b"".join(struct.pack("<IH", offset, share) for offset, share in rollout["steps"])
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
