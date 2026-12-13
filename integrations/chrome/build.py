"""Package the Manifest V3 companion with existing project assets. No network."""
from hashlib import sha256
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo
import json

SOURCE = Path(__file__).resolve().parent
ROOT = SOURCE.parents[1]
OUT = ROOT / ".local/preview"
UNPACKED = OUT / "chrome"
SHARED = ROOT / "website/shared"
FONTS = ROOT / "design/assets/fonts"
ICONS = ROOT / "design/assets/icons"


def build():
    version = json.loads((SOURCE / "manifest.json").read_text(encoding="utf-8"))["version_name"]
    package = OUT / f"qubiqoin-chrome-{version}.zip"
    assets = [
        *(SOURCE / f for f in ("manifest.json", "worker.js", "wallet.html", "wallet.css", "wallet.js")),
        *(SHARED / f for f in ("qid-card.js", "qrcode.js", "qrcode-license.txt", "worldmap.js",
                               "flags.woff2", "flags-license.txt")),
        *(FONTS / f for f in ("inter-400.woff2", "inter-600.woff2", "Inter-OFL.txt",
                               "jetbrains-mono-400.woff2", "JetBrainsMono-OFL.txt",
                               "space-grotesk-700.woff2", "SpaceGrotesk-OFL.txt")),
        *(ICONS / f for f in ("favicon-16.png", "favicon-32.png", "favicon-48.png", "icon-128.png", "icon-192.png")),
        *(ROOT / "design/assets/brand" / f for f in ("qubiqoin-mark-on-dark.svg", "qubiqoin-lockup-horizontal-dark.svg")),
        ROOT / "apps/qubiqoin-wallet/ui/audio.js",
        ROOT / "LICENSE-MIT", ROOT / "LICENSE-APACHE", ROOT / "NOTICE",
    ]
    UNPACKED.mkdir(parents=True, exist_ok=True)
    with ZipFile(package, "w") as archive:
        for asset in assets:
            data = asset.read_bytes()
            if asset.suffix not in (".png", ".woff2"):
                data = data.replace(b"\r\n", b"\n")
            (UNPACKED / asset.name).write_bytes(data)
            item = ZipInfo(asset.name, date_time=(2026, 12, 13, 0, 0, 0))
            item.create_system = 3
            item.external_attr = 0o100644 << 16
            archive.writestr(item, data, ZIP_DEFLATED, compresslevel=9)
    print(sha256(package.read_bytes()).hexdigest(), package.name)
    return package


if __name__ == "__main__":
    build()
