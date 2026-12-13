"""Refresh wordmarks from the common vector source in build_brand.py."""
from pathlib import Path

import build_brand


def build() -> list[Path]:
    build_brand.logos()
    return sorted(p for stem in ("wordmark", "lockup-horizontal")
                  for p in build_brand.LOGOS.glob(f"qubiqoin-{stem}-*.svg"))


if __name__ == "__main__":
    for path in build():
        print("wrote", path.relative_to(build_brand.ROOT).as_posix())
