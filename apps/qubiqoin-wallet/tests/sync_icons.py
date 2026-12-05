"""Copies the icon geometry of the websites into the wallet's page.

The websites draw their line icons from website/icons.py (24 x 24 grid, stroke only). The
wallet uses the same geometry so that both feel like one product. Its page cannot load a
sprite file from the site, so the symbols are vendored into ui/index.html between the two
marker comments; this script rewrites that block, and the Rust test
`the_icons_are_the_websites_icons` fails when the block and website/icons.py disagree.

Run it after website/icons.py changed:  python apps/qubiqoin-wallet/tests/sync_icons.py
It reads website/icons.py and writes apps/qubiqoin-wallet/ui/index.html. Nothing else.
"""
import importlib.util
import io
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", "..", ".."))
INDEX = os.path.join(HERE, "..", "ui", "index.html")
BEGIN = "<!-- icons:website begin -->"
END = "<!-- icons:website end -->"

# wallet symbol id -> icon name in website/icons.py. The list is repeated in src/assets.rs.
FROM_WEBSITE = [
    ("overview", "layers"), ("history", "clock"), ("qid", "q"), ("mining", "chip"),
    ("dna", "nodes"), ("security", "shield"), ("about", "info"), ("info", "info"),
    ("lock", "lock"), ("search", "search"), ("theme", "theme"), ("copy", "copy"),
    ("check", "check"), ("alert", "warn"), ("external", "external"), ("wallet", "wallet"),
    ("key", "key"), ("chevron", "caret"), ("x", "close"), ("eye", "eye"), ("globe", "globe"),
    ("pick", "pickaxe"), ("box", "cube"), ("coins", "coins"), ("node", "node"), ("map", "map"),
    ("list", "list"), ("tag", "tag"), ("download", "download"), ("book", "book"),
]


def main():
    spec = importlib.util.spec_from_file_location("site_icons", os.path.join(ROOT, "website", "icons.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    lines = [BEGIN]
    for wallet_id, name in FROM_WEBSITE:
        lines.append('  <symbol id="i-%s" viewBox="0 0 24 24">%s</symbol>' % (wallet_id, mod.ICONS[name]))
    lines.append("  " + END)
    text = io.open(INDEX, encoding="utf-8").read()
    a, b = text.index(BEGIN), text.index(END) + len(END)
    out = text[:a] + "\n".join(lines) + text[b:]
    if out != text:
        io.open(INDEX, "w", encoding="utf-8", newline="\n").write(out)
        print("ui/index.html: icons updated")
    else:
        print("ui/index.html: icons already current")


if __name__ == "__main__":
    sys.exit(main())
