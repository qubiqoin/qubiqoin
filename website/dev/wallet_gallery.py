"""Export the wallet walkthrough to both sites. Requires Pillow.

Run apps/qubiqoin-wallet/tests/screenshots.py and the release gallery checks,
review the captures, then run python website/dev/wallet_gallery.py. The
walkthrough uses private test or sample screens listed in the manifest.
Four supplementary figures use the same published captures as the README.
"""
import json
from pathlib import Path

from PIL import Image

SITE = Path(__file__).resolve().parents[1]
SOURCE = SITE.parent / "docs/evidence/wallet"
OUT = SITE / "shared/img"
SCREENS = {
    "overview-light": "03", "overview-dark": "26", "overview": "26",
    "mining-light": "06", "mining-dark": "29", "mining": "29",
    "send-light": "09", "review-light": "10", "send-review": "27",
    "review-dark": "27", "signing-light": "11", "receive-light": "14",
    "history-light": "15", "qid-light": "34", "command-light": "24",
    "dna-full-light": "18", "dna-map-light": "19", "dna-light-dark": "32",
    "dna-switch-dark": "31", "security-light": "22", "security-dark": "30",
    "welcome-light": "40", "restore-light": "41", "create-light": "42",
    "phrase-light": "43", "confirm-light": "45", "first-dna-light": "46",
}
RELEASE_FIGURES = {
    "wallet-echange": (1536, 1080),
    "wallet-console": (1500, 1080),
    "wallet-card": (1500, 1080),
    "chrome": (792, 1180),
}


def main():
    shots = json.loads((SOURCE / "manifest.json").read_text(encoding="utf-8"))["screenshots"]
    lookup = {s["file"].split("-", 1)[0]: s for s in shots}
    for name, index in SCREENS.items():
        shot = lookup[index]
        filename = shot["file"]
        source = "fixture" if int(index) >= 40 else "devnet-run"
        if Path(filename).name != filename or shot["data_source"] != source:
            raise ValueError("Unexpected screenshot source for " + name)
        path = SOURCE / filename
        if path.stat().st_size != shot["bytes"]:
            raise ValueError("Capture differs from the manifest for " + name)
        with Image.open(path) as original:
            if original.size != (1280, 860):
                raise ValueError("Unexpected capture size for " + name)
            scaled = original.convert("RGB").resize((960, 645), Image.Resampling.LANCZOS)
            scaled.save(OUT / f"wallet-{name}.webp", quality=92, method=6)
    print(f"Exported {len(SCREENS)} wallet screenshots.")
    for name, size in RELEASE_FIGURES.items():
        with Image.open(SITE.parent / "docs/images" / (name + ".png")) as original:
            if original.size != size:
                raise ValueError("Update gallery dimensions for " + name)
            original.convert("RGB").save(OUT / (name + ".webp"), quality=93, method=6)
    print(f"Exported {len(RELEASE_FIGURES)} release figures.")


if __name__ == "__main__":
    main()
