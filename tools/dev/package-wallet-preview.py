"""Package the Windows test channel using an explicit, closed list of inputs.

Run after cargo build --release --locked -p qubiqoin-wallet -p qubiqoind
-p qubiqoin-miner --features qubiqoin-wallet/preview and integrations/chrome/build.py.
The previous signed distribution is a source of DB-IP data only.
"""
import argparse
from hashlib import sha256
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / ".local/preview"
VERSION = "1.1.0-preview.1"
STABLE_HASH = "568d9eead4a0992c35d2bb70ac6a8b363f26ae87fc0cb178b24c3c566cf28ed1"


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stable-zip", required=True, type=Path)
    parser.add_argument("--bin-dir", type=Path, default=ROOT / "target/release")
    args = parser.parse_args()
    if digest(args.stable_zip) != STABLE_HASH:
        parser.error("Expected the official v1.0.2 Windows portable archive")
    chrome = OUT / f"qubiqoin-chrome-{VERSION}.zip"
    if not chrome.is_file():
        parser.error("Run integrations/chrome/build.py first")
    files = {}
    for name in ("qubiqoin-wallet.exe", "qubiqoind.exe", "qubiqoin-miner.exe"):
        files[name] = (args.bin_dir / name).read_bytes()
    if VERSION.encode("utf-16-le") not in files["qubiqoin-wallet.exe"] or b"preview-1.1" not in files["qubiqoin-wallet.exe"]:
        parser.error("Use the wallet compiled with the preview feature")
    geo = "geo/dbip-country-lite.csv"
    with ZipFile(args.stable_zip) as stable:
        files[geo] = stable.read(geo)
    for file in ("LICENSE-APACHE", "LICENSE-MIT", "NOTICE", "docs/wallet-preview.md",
                 "docs/wallet-preview-ka.md", "docs/spec/echange-price.md",
                 "docs/spec/echange-protocol.md", "docs/third-party-licenses.md",
                 "docs/licenses/hex_lit-MITNFA.txt", "website/shared/flags-license.txt",
                 "website/shared/img/zarazi-license.txt", "website/shared/qrcode-license.txt",
                 "design/assets/fonts/Inter-OFL.txt", "design/assets/fonts/JetBrainsMono-OFL.txt",
                 "design/assets/fonts/SpaceGrotesk-OFL.txt", "integrations/chrome/README.md"):
        files[file] = (ROOT / file).read_bytes().replace(b"\r\n", b"\n")
    files["START-HERE.txt"] = (
        f"QUBIQOIN Wallet {VERSION} | Test coins only\r\n\r\n"
        "Read docs/wallet-preview.md or docs/wallet-preview-ka.md first.\r\n"
        "Extract all files together into a fresh directory. Start qubiqoin-wallet.exe.\r\n"
        "Use a new Devnet wallet. Never enter a real recovery phrase here.\r\n"
        "Bitcoin Core regtest is separate and required only for swap testing.\r\n"
        "QBQ stays locked until day 49, even on cancellation. Read the day-50 refund warning.\r\n"
        "No automatic updates or mainnet trading. This is an unsigned preview.\r\n"
        "https://qubiqoin.org/docs/wallet-handbook/\r\n"
    ).encode()
    portable = OUT / f"QUBIQOIN-{VERSION}-windows-x64-portable.zip"
    with ZipFile(portable, "w") as archive:
        for name, payload in sorted(files.items()):
            item = ZipInfo(name, (2026, 12, 13, 0, 0, 0))
            item.create_system = 3
            item.external_attr = (0o100755 if name.endswith(".exe") else 0o100644) << 16
            archive.writestr(item, payload, ZIP_DEFLATED, compresslevel=9)
    for path in (portable, chrome):
        with ZipFile(path) as archive:
            if archive.testzip() is not None:
                raise ValueError(f"Corrupt ZIP {path.name}")
    sums = "".join(f"{digest(path)}  {path.name}\n" for path in (portable, chrome))
    (OUT / "SHA256SUMS").write_bytes(sums.encode("ascii"))
    print(sums, end="")


if __name__ == "__main__":
    main()
