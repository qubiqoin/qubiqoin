"""Resolve the PNG walkthroughs used by each public site."""
from pathlib import Path
import re

SITE = Path(__file__).resolve().parent
REPO = SITE.parent


def captures(site):
    sources = list((SITE / "pages" / site).rglob("*.html"))
    if site == "org":
        sources.extend((SITE / "docs").rglob("*.md"))
    names = {name for source in sources for name in
             re.findall(r"/s/img/([a-z0-9-]+\.png)", source.read_text(encoding="utf-8"))}
    result = {}
    for name in sorted(names):
        if name.startswith(("wallet-confirm", "wallet-phrase")):
            raise ValueError("Recovery screen in public gallery")
        parent = "integrations/android/screenshots" if name.startswith("android-") else "docs/images"
        result[name] = REPO / parent / name
    return result
