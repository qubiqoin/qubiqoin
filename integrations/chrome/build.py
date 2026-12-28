"""Build the locked wallet core, then package the Manifest V3 extension."""
from hashlib import sha256
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo
import json
import os
import subprocess

SOURCE = Path(__file__).resolve().parent
ROOT = SOURCE.parents[1]
OUT = ROOT / ".local/preview"
UNPACKED = OUT / "chrome"
SHARED = ROOT / "website/shared"
FONTS = ROOT / "design/assets/fonts"
ICONS = ROOT / "design/assets/icons"


def engine():
    cargo = SOURCE / "engine"
    target = Path(os.environ.get("QBQ_WASM_TARGET", ROOT / ".local/chrome-engine")).resolve()
    bindgen = os.environ.get("QBQ_WASM_BINDGEN", "wasm-bindgen")
    if subprocess.check_output([bindgen, "--version"], text=True).strip() != "wasm-bindgen 0.2.130":
        raise RuntimeError("Use wasm-bindgen-cli 0.2.130.")
    env = os.environ.copy()
    # Avoid embedding developer-specific paths in generated code.
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join([
        "-Clink-arg=-zstack-size=8388608",
        f"--remap-path-prefix={ROOT}=qubiqoin",
        f"--remap-path-prefix={Path.home()}=home",
        f"--remap-path-prefix={Path(env.get('CARGO_HOME',Path.home()/'.cargo'))}=cargo",
    ])
    subprocess.run(["cargo", "build", "--release", "--locked", "--target", "wasm32-unknown-unknown",
                    "--target-dir", str(target)], cwd=cargo, env=env, check=True)
    generated = target / "bindings"
    subprocess.run([bindgen, str(target / "wasm32-unknown-unknown/release/qubiqoin_chrome.wasm"),
                    "--target", "web", "--no-typescript", "--out-name", "engine",
                    "--out-dir", str(generated)], check=True)
    return [generated / "engine.js", generated / "engine_bg.wasm"]


def build():
    version = json.loads((SOURCE / "manifest.json").read_text(encoding="utf-8"))["version_name"]
    package = OUT / f"qubiqoin-chrome-{version}.zip"
    assets = [
        *engine(),
        *(SOURCE / f for f in ("manifest.json", "worker.js", "wallet.html", "wallet.css", "wallet.js",
                               "signer.js", "payments.js")),
        *(SHARED / f for f in ("qid-card.js", "qrcode.js", "qrcode-license.txt", "worldmap.js",
                               "flags.woff2", "flags-license.txt")),
        *(FONTS / f for f in ("inter-400.woff2", "inter-600.woff2", "Inter-OFL.txt",
                               "jetbrains-mono-400.woff2", "JetBrainsMono-OFL.txt",
                               "space-grotesk-700.woff2", "SpaceGrotesk-OFL.txt")),
        *(ICONS / f for f in ("favicon-16.png", "favicon-32.png", "favicon-48.png", "icon-128.png", "icon-192.png")),
        *(ROOT / "design/assets/brand" / f for f in ("qubiqoin-mark-on-dark.svg", "qubiqoin-lockup-horizontal-dark.svg",
                                                       "qubiqoin-lockup-horizontal-light.svg")),
        ROOT / "apps/qubiqoin-wallet/ui/audio.js",
        ROOT / "LICENSE-MIT", ROOT / "LICENSE-APACHE", ROOT / "NOTICE", ROOT / "docs/third-party-licenses.md",
    ]
    UNPACKED.mkdir(parents=True, exist_ok=True)
    # Clear only the obsolete, generated assets in the unpacked build.
    for old in ("exchange.js","exchange.css","market.mjs","market-math.mjs","order-tools.js","locked-book.js",
                "quote-chart.js","quote-chart.css","quote-ticket.js","quote-ticket.css","exchange-terminal.js","exchange-terminal.css"):
        (UNPACKED / old).unlink(missing_ok=True)
    with ZipFile(package, "w") as archive:
        for asset in assets:
            data = asset.read_bytes()
            if asset.suffix not in (".png", ".woff2", ".wasm"):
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
