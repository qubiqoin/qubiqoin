"""Check the reviewed screenshots shared by the README and public sites.

Run python website/dev/wallet_gallery.py before building the sites. Store
reviewed PNGs in docs/images or integrations/android/screenshots. The site
builder copies only the screenshots referenced by each site's own pages.
The original desktop test manifest, including recovery fixtures, stays private
to the test workflow. Never publish wallet backups in the walkthrough.
"""
from html.parser import HTMLParser
from pathlib import Path
import struct
import sys

SITE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SITE))
from gallery import captures  # noqa: E402


def size(path):
    with path.open("rb") as f:
        header = f.read(24)
    if not header.startswith(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"):
        raise ValueError(f"Invalid screenshot format in {path}")
    return struct.unpack(">II", header[16:])


class Gallery(HTMLParser):
    def __init__(self, images):
        super().__init__()
        self.images = images

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        src = attrs.get("src", "")
        if tag == "img" and src.startswith("/s/img/") and src.endswith(".png"):
            actual = self.images[src.split("/")[-1]]
            expected = int(attrs["width"]), int(attrs["height"])
            if expected != actual or not attrs.get("alt", "").strip():
                raise ValueError(f"Check image description and dimensions of {src} ({actual})")


def main():
    for site in ("com", "org"):
        images = {name: size(path) for name, path in captures(site).items()}
        check = Gallery(images)
        for page in (SITE / "pages" / site).rglob("*.html"):
            check.feed(page.read_text(encoding="utf-8"))
        check.close()
        print(f"{site} {len(images)} referenced screenshots checked")


if __name__ == "__main__":
    main()
