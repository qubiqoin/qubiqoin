"""Assemble design/dist/qubiqoin-brand-kit.zip.

The kit is a build output (design/dist/ is not tracked). Everything in it is
copied from design/assets. The logo palette is independent
of the original desktop theme, whose contrast tables remain in the guide.

Contents
  logos/svg/        every brand SVG (mark, tiles, wordmarks, lockups)
  logos/png/        the same as PNG
  icons/            favicons, app icons, Windows .ico
  banners/          social cards and README banners
  fonts/            the Latin font files used by the guide, with their OFL texts
  brand-guide.html  one-page colour and typography reference
  brand-guide.md    the same as Markdown
  USAGE.txt         clear space, minimum sizes, do and do not, use of the marks
  SHA256SUMS.txt    checksums of every file above

The archive is reproducible: entries are sorted and carry a fixed timestamp.

Run:  python tools/design/build_brand.py        (first, if assets changed)
      python tools/design/build_brand_kit.py
"""
from __future__ import annotations

import hashlib
import html
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import contrast_check as cc  # noqa: E402

REPO = Path(__file__).resolve().parents[2]
ASSETS = REPO / "design" / "assets"
DIST = REPO / "design" / "dist"
KIT = DIST / "qubiqoin-brand-kit.zip"
ROOT = "qubiqoin-brand-kit"
FIXED_TIME = (2026, 1, 1, 0, 0, 0)

BANNERS = ("github-avatar.png", "og-image.png", "twitter-card.png", "github-social-preview.png", "readme-banner-dark.png", "readme-banner-light.png")
KIT_FONTS = ("space-grotesk-600.woff2", "space-grotesk-700.woff2", "inter-400.woff2", "inter-600.woff2", "jetbrains-mono-400.woff2")

BRAND_COLOURS = [
    ("Scarlet", "#ff3046", "Ring on dark backgrounds"),
    ("Ice", "#ffffff", "Tail and wordmark on dark backgrounds"),
    ("Ink", "#0b0b0d", "Dark background"),
    ("Crimson", "#d90927", "Ring on light backgrounds"),
    ("Signal red", "#ed142e", "Primary mark"),
    ("Obsidian", "#101013", "Wordmark on light backgrounds"),
    ("Frost", "#f8f8fa", "Light background"),
]
ROLES = [
    ("Page", "--bg-app"), ("Surface", "--bg-card"), ("Elevated surface", "--bg-pop"), ("Code surface", "--bg-code"),
    ("Text", "--text-primary"), ("Secondary text", "--text-secondary"), ("Muted text", "--text-tertiary"),
    ("Hairline", "--line"), ("Strong border", "--line-strong"),
    ("Primary button", "--btn-primary-bg"), ("Primary, hover", "--btn-primary-bg-hover"), ("Primary, active", "--btn-primary-bg-active"),
    ("Primary button text", "--btn-primary-text"), ("Accent", "--accent"), ("Link", "--link"), ("Focus ring", "--focus-color"),
    ("Success", "--status-success"), ("Warning", "--status-warning"), ("Error", "--status-error"),
]
MAIN_PAIRINGS = [
    "Body text on page", "Body text on surface", "Secondary text on surface", "Muted text on surface",
    "Primary button text, default", "Primary button text, hover", "Primary button text, active",
    "Link on page", "Link on surface", "Focus ring against page", "Focus ring against surface",
    "Strong border against surface", "Success text on its tint (in a card)", "Warning text on its tint (in a card)",
    "Error text on its tint (in a card)", "Disabled text on disabled fill",
]
TYPE = [
    ("Display", "Space Grotesk 700", "Headlines and large figures", "64 / 48 / 36 px, tracking -0.035 em"),
    ("Heading", "Space Grotesk 600 and 700", "Section titles", "28 / 22 px, tracking -0.02 em"),
    ("Interface", "Inter 400 and 600", "Body text, labels, controls", "18 / 16 / 14 / 13 / 12 px"),
    ("Numbers", "JetBrains Mono 400", "Amounts in tables, hashes, addresses", "14 / 12.5 px, tabular"),
]

USAGE = """QBQ BRAND KIT
==================

QBQ runs on the QUBIQOIN Network. The base unit is the qubit.
Primary line:     Built for today. Aiming for 1,000 years.
Supporting line:  Two post-quantum signatures per signer. Full nodes verify both.

This file is a usage guideline, not a licence. See the LICENSE files of the
QUBIQOIN repository for the terms that apply to the files themselves, and
fonts/*-OFL.txt for the fonts.


WHAT IS IN THE KIT
------------------
logos/svg/   Vector originals. Prefer these.
               qubiqoin-mark.svg                 one colour, takes the text colour (currentColor)
               qubiqoin-mark-blue.svg            red single-colour mark
               qubiqoin-mark-on-light.svg        crimson and ink, for light backgrounds
               qubiqoin-mark-on-dark.svg         scarlet and white, for dark backgrounds
               qubiqoin-tile-blue.svg            app tile on red (48 px and larger)
               qubiqoin-tile-small.svg           small tile for 16 to 32 px (favicons, small icons)
               qubiqoin-tile-light.svg / -dark   tile on white / on near-black
               qubiqoin-wordmark-light / -dark   QBQ, for light / dark backgrounds
               qubiqoin-lockup-horizontal-*      mark + QBQ
logos/png/   Transparent marks and wordmarks, plus ready-to-use square tiles.
             For a round profile, use qubiqoin-github-dark-1024.png at minimum
             zoom. The wide version adds extra margin. Light and red versions
             and smaller 512 px exports are also included.
icons/       favicon.ico (16, 32, 48), qubiqoin.ico for Windows (16 to 256),
             qbq-coin.svg and qbq-coin-192.png for the desktop app,
             favicon.svg, apple-touch-icon.png (180), icon-128.png, icon-192.png,
             icon-512.png,
             icon-maskable-512.png.
banners/     og-image.png 1200 x 630, twitter-card.png 1200 x 600,
             github-social-preview.png 1280 x 640, github-avatar.png 1024 x 1024,
             README banners 1280 x 320.
fonts/       The Latin files of Space Grotesk, Inter and JetBrains Mono used by
             brand-guide.html, with their SIL Open Font License texts.

In the file names, "light" and "dark" name the BACKGROUND the file is made for.
The name is drawn as vector outlines and needs no installed font.


COLOURS
-------
""" + "\n".join(f"{name:10s} {colour}    {use}" for name, colour, use in BRAND_COLOURS) + """


CLEAR SPACE
-----------
Keep a margin free of text, other logos and edges on every side of the mark.
The margin is 14 units on the 64-unit grid, about 22 percent of the mark's
height and equal to the thickness of its vertical strokes. The same
distance applies around the wordmark and the lockups, measured from the
outermost ink. The app tiles already contain their own margin.


MINIMUM SIZES
-------------
Mark                       16 px on screen, 5 mm in print
App tile                   16 px; use qubiqoin-tile-small.svg up to 32 px
Wordmark                   16 px high on screen, 5 mm in print
Lockup (mark + name)       24 px high on screen, 8 mm in print
Below these sizes use the mark alone.


DO
--
- Use the supplied files, at any size at or above the minimum.
- Use crimson and ink on light backgrounds and scarlet and white on dark backgrounds.
- Use the one-colour mark (ink or white) where colour is not available.
- Keep at least 3:1 contrast between the mark and what is behind it.
- Write QBQ for both the currency and its ticker and QUBIQOIN for the network.


DO NOT
------
- Do not redraw, trace, stretch, squeeze, rotate, mirror or skew the mark.
- Do not change its colours to ones outside this kit, and do not fill it with
  gradients, images or patterns.
- Do not add shadows, glows, outlines, bevels or other effects.
- Do not place it on busy photographs or on backgrounds with low contrast.
- Do not set the name in another typeface and present it as the wordmark.
- Do not put the mark inside another shape, badge or logo; use the tiles.
- Do not crop the mark or let anything enter its clear space.
- Do not make the mark part of another name, logo or icon.


USE OF THE NAME AND THE MARKS
-----------------------------
The QUBIQOIN name and marks may be used to refer to the QUBIQOIN project, its
network and its software: for example in articles, guides, wallets, explorers,
mining software, pools and exchange listings.

They may not be used in a way that implies endorsement by, sponsorship from or
affiliation with the QUBIQOIN project, and they may not be used as the name or
the logo of another product, service, company or network.

If your use could be read as official, say plainly that it is not.
"""


def theme_values() -> dict[str, dict[str, str]]:
    themes, problems = cc.load_themes(cc.TOKENS)
    if problems:
        raise SystemExit("tokens.css has problems; run tools/design/contrast_check.py")
    return themes


def value(tokens: dict[str, str], name: str) -> str:
    return cc.resolve(tokens, name)


def flat_hex(tokens: dict[str, str], name: str, under: str = "--bg-card") -> str:
    """The colour as it appears: translucent tokens are shown over the surface."""
    return cc.to_hex(cc.over(cc.parse_color(value(tokens, name)), cc.flatten(tokens, [under])))


def contrast_rows():
    themes = theme_values()
    rows = cc.evaluate(themes)
    failures = [r for r in rows if not r[9]]
    if failures:
        raise SystemExit("contrast check fails; fix tokens.css before building the kit")
    table = []
    for label in MAIN_PAIRINGS:
        pair = {r[0]: r for r in rows if r[1] == label}
        if set(pair) != {"light", "dark"}:
            raise SystemExit(f"pairing {label!r} is not declared in contrast_check.py")
        table.append((label, pair["light"][6], pair["dark"][6], pair["light"][8]))
    return themes, table


def guide_markdown(themes, table) -> str:
    light, dark = themes["light"], themes["dark"]
    out = [
        "# QBQ brand guide",
        "",
        "QBQ on the QUBIQOIN Network. Base unit: qubit.",
        "",
        "> Built for today. Aiming for 1,000 years.",
        ">",
        "> Two post-quantum signatures per signer. Full nodes verify both.",
        "",
        "## Logo",
        "",
        "The Q has an open hexagonal ring and a separate diagonal on a 64-unit grid.",
        "Use the originals in `logos/`. See `USAGE.txt` for clear space and minimum sizes.",
        "",
        "## Brand colours",
        "",
        "| Name | Value | Use |",
        "|---|---|---|",
    ]
    for name, v, use in BRAND_COLOURS:
        out.append(f"| {name} | `{v}` | {use} |")
    out += ["", "## Desktop theme reference", "", "Desktop UI colours follow the shared design tokens. Translucent values are given as written in the token file.", "",
            "| Role | Token | Light | Dark |", "|---|---|---|---|"]
    for name, token in ROLES:
        out.append(f"| {name} | `{token}` | `{value(light, token)}` | `{value(dark, token)}` |")
    out += ["", "## Contrast", "", "WCAG 2 contrast ratios, measured from the token file by `tools/design/contrast_check.py`.", "",
            "| Pairing | Light | Dark | Minimum |", "|---|---:|---:|---:|"]
    for label, lr, dr, need in table:
        out.append(f"| {label} | {lr:.2f} | {dr:.2f} | {need:.1f} |")
    out += ["", "The primary action uses crimson with white text.", "",
            "## Typography", "", "| Role | Typeface | Use | Sizes |", "|---|---|---|---|"]
    for role, face, use, sizes in TYPE:
        out.append(f"| {role} | {face} | {use} | {sizes} |")
    out += ["", "All three typefaces are under the SIL Open Font License 1.1 (see `fonts/`). Figures use tabular numerals.", ""]
    return "\n".join(out)


def guide_html(themes, table) -> str:
    light, dark = themes["light"], themes["dark"]
    e = html.escape
    css = [
        '@font-face{font-family:"Space Grotesk";src:url("fonts/space-grotesk-600.woff2") format("woff2");font-weight:600}',
        '@font-face{font-family:"Space Grotesk";src:url("fonts/space-grotesk-700.woff2") format("woff2");font-weight:700}',
        '@font-face{font-family:"Inter";src:url("fonts/inter-400.woff2") format("woff2");font-weight:400}',
        '@font-face{font-family:"Inter";src:url("fonts/inter-600.woff2") format("woff2");font-weight:600}',
        '@font-face{font-family:"JetBrains Mono";src:url("fonts/jetbrains-mono-400.woff2") format("woff2");font-weight:400}',
        f"body{{margin:0;background:{value(light, '--bg-app')};color:{value(light, '--text-primary')};font:16px/1.6 Inter,system-ui,sans-serif}}",
        "main{max-width:1040px;margin:0 auto;padding:48px 28px 72px}",
        'h1,h2{font-family:"Space Grotesk",Inter,sans-serif;letter-spacing:-.03em;line-height:1.1;margin:0}',
        "h1{font-size:48px;font-weight:700}h2{font-size:26px;font-weight:700;margin:44px 0 14px}",
        f"p{{margin:10px 0;max-width:70ch}}.lead{{font-size:18px;color:{value(light, '--text-secondary')}}}",
        f".grid{{display:grid;grid-template-columns:repeat(auto-fill,minmax(210px,1fr));gap:12px}}",
        f".card{{background:#fff;border:1px solid {flat_hex(light, '--line')};border-radius:12px;padding:12px}}",
        f".chip{{height:56px;border-radius:6px;border:1px solid {flat_hex(light, '--line-mid')};margin-bottom:8px}}",
        f".card b{{display:block;font-size:14px}}.card code,.card small{{display:block;font:12px/1.5 \"JetBrains Mono\",monospace;color:{value(light, '--text-secondary')}}}",
        ".logos{display:grid;grid-template-columns:1fr 1fr;gap:12px}",
        f".panel{{border-radius:16px;padding:28px;border:1px solid {flat_hex(light, '--line-mid')};display:grid;gap:20px;justify-items:start}}",
        f".panel.dark{{background:{value(dark, '--bg-app')}}}.panel.light{{background:#fff}}.panel img{{display:block;max-width:100%;height:auto}}",
        ".row{display:flex;gap:16px;align-items:flex-end;flex-wrap:wrap}",
        f"table{{border-collapse:collapse;width:100%;font-size:14px;background:#fff;border:1px solid {flat_hex(light, '--line')};border-radius:12px;overflow:hidden}}",
        f"th,td{{text-align:left;padding:9px 12px;border-bottom:1px solid {flat_hex(light, '--line')}}}th{{font-weight:600;color:{value(light, '--text-secondary')}}}",
        'td.n,th.n{text-align:right;font-family:"JetBrains Mono",monospace;font-variant-numeric:tabular-nums}td code{font:12.5px "JetBrains Mono",monospace}',
        '.d1{font:700 56px/1.05 "Space Grotesk",sans-serif;letter-spacing:-.035em}.d2{font:600 26px/1.2 "Space Grotesk",sans-serif;letter-spacing:-.02em}',
        '.d3{font:400 16px/1.6 Inter,sans-serif}.d4{font:400 14px/1.5 "JetBrains Mono",monospace;font-variant-numeric:tabular-nums}',
        f".sw{{display:inline-block;width:12px;height:12px;border-radius:3px;border:1px solid {flat_hex(light, '--line-mid')};vertical-align:-1px;margin-right:6px}}",
        "@media (max-width:720px){.logos{grid-template-columns:1fr}h1{font-size:36px}.d1{font-size:38px}}",
    ]
    swatch_css: list[str] = []

    def swatch(colour: str) -> str:
        cls = f"c{len(swatch_css)}"
        swatch_css.append(f".{cls}{{background:{colour}}}")
        return cls

    brand_cards = []
    for name, v, use in BRAND_COLOURS:
        brand_cards.append(f'<div class="card"><div class="chip {swatch(v)}"></div><b>{e(name)}</b><code>{e(v)}</code><small>{e(use)}</small></div>')
    role_rows = []
    for name, token in ROLES:
        lv, dv = value(light, token), value(dark, token)
        role_rows.append(
            f'<tr><td>{e(name)}</td><td><code>{e(token)}</code></td>'
            f'<td><span class="sw {swatch(flat_hex(light, token))}"></span><code>{e(lv)}</code></td>'
            f'<td><span class="sw {swatch(flat_hex(dark, token))}"></span><code>{e(dv)}</code></td></tr>')
    contrast_rows_html = [
        f'<tr><td>{e(label)}</td><td class="n">{lr:.2f}</td><td class="n">{dr:.2f}</td><td class="n">{need:.1f}</td></tr>'
        for label, lr, dr, need in table
    ]
    type_rows = [f"<tr><td>{e(r)}</td><td>{e(f)}</td><td>{e(u)}</td><td>{e(s)}</td></tr>" for r, f, u, s in TYPE]
    body = f"""<main>
<img src="logos/svg/qubiqoin-lockup-horizontal-light.svg" alt="QBQ" width="296" height="64">
<h1>Brand guide</h1>
<p class="lead">QBQ on the QUBIQOIN Network. Built for today. Aiming for 1,000 years. Two post-quantum signatures per signer. Full nodes verify both.</p>

<h2>Logo</h2>
<p>The Q has an open hexagonal ring and a separate diagonal on a 64-unit grid. Clear space, minimum sizes and the rules for using the marks are in USAGE.txt.</p>
<div class="logos">
<div class="panel light"><div class="row"><img src="logos/svg/qubiqoin-mark-blue.svg" alt="" width="96" height="96"><img src="logos/svg/qubiqoin-mark-on-light.svg" alt="" width="48" height="48"><img src="logos/svg/qubiqoin-tile-blue.svg" alt="" width="64" height="64"><img src="logos/svg/qubiqoin-tile-light.svg" alt="" width="64" height="64"><img src="logos/svg/qubiqoin-tile-small.svg" alt="" width="32" height="32"><img src="logos/svg/qubiqoin-tile-small.svg" alt="" width="16" height="16"></div><img src="logos/svg/qubiqoin-lockup-horizontal-light.svg" alt="QBQ lockup for light backgrounds" width="296" height="64"></div>
<div class="panel dark"><div class="row"><img src="logos/svg/qubiqoin-mark-blue.svg" alt="" width="96" height="96"><img src="logos/svg/qubiqoin-mark-on-dark.svg" alt="" width="48" height="48"><img src="logos/svg/qubiqoin-tile-blue.svg" alt="" width="64" height="64"><img src="logos/svg/qubiqoin-tile-dark.svg" alt="" width="64" height="64"><img src="logos/svg/qubiqoin-tile-small.svg" alt="" width="32" height="32"><img src="logos/svg/qubiqoin-tile-small.svg" alt="" width="16" height="16"></div><img src="logos/svg/qubiqoin-lockup-horizontal-dark.svg" alt="QBQ lockup for dark backgrounds" width="296" height="64"></div>
</div>

<h2>Brand colours</h2>
<div class="grid">{''.join(brand_cards)}</div>

<h2>Desktop theme reference</h2>
<p>Desktop UI colours follow the shared design tokens. Translucent values are written as in the token file; the small square shows them over the surface.</p>
<table><thead><tr><th>Role</th><th>Token</th><th>Light</th><th>Dark</th></tr></thead><tbody>{''.join(role_rows)}</tbody></table>

<h2>Contrast</h2>
<p>WCAG 2 contrast ratios, measured from the token file.</p>
<table><thead><tr><th>Pairing</th><th class="n">Light</th><th class="n">Dark</th><th class="n">Minimum</th></tr></thead><tbody>{''.join(contrast_rows_html)}</tbody></table>

<h2>Typography</h2>
<p class="d1">Built for today. Aiming for 1,000 years.</p>
<p class="d2">Two post-quantum signatures per signer. Full nodes verify both.</p>
<p class="d3">Inter carries the interface: body text, labels and controls, in regular and semibold.</p>
<p class="d4">0123456789  1,284,019.5274 QBQ  9f2c4a7de1b05863</p>
<table><thead><tr><th>Role</th><th>Typeface</th><th>Use</th><th>Sizes</th></tr></thead><tbody>{''.join(type_rows)}</tbody></table>
<p>Space Grotesk, Inter and JetBrains Mono are under the SIL Open Font License 1.1; the licence texts are in the fonts folder.</p>
</main>"""
    style = "\n".join(css + swatch_css)
    return ("<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n"
            "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n"
            "<title>QBQ brand guide</title>\n<style>\n" + style + "\n</style>\n</head>\n<body>\n" + body + "\n</body>\n</html>\n")


def collect() -> dict[str, bytes]:
    files: dict[str, bytes] = {}

    def add_dir(src: Path, dest: str, pattern: str, only=None):
        found = sorted(src.glob(pattern))
        if only is not None:
            found = [p for p in found if p.name in only]
            missing = set(only) - {p.name for p in found}
            if missing:
                raise SystemExit(f"missing in {src}: {sorted(missing)}; run tools/design/build_brand.py")
        if not found:
            raise SystemExit(f"nothing matches {src / pattern}; run tools/design/build_brand.py")
        for p in found:
            data = p.read_bytes()
            if dest == "icons" and p.name in BANNERS:
                continue
            files[f"{dest}/{p.name}"] = data.replace(b"\r\n", b"\n") if p.suffix in (".svg", ".txt") else data

    add_dir(ASSETS / "brand", "logos/svg", "*.svg")
    add_dir(ASSETS / "brand" / "png", "logos/png", "*.png")
    for pattern in ("*.svg", "*.ico", "*.png"):
        add_dir(ASSETS / "icons", "icons", pattern)
    add_dir(ASSETS / "icons", "banners", "*.png", only=BANNERS)
    for filename in ("LICENSE-APACHE", "LICENSE-MIT", "NOTICE"):
        files[filename] = (REPO / filename).read_bytes().replace(b"\r\n", b"\n")
    add_dir(ASSETS / "fonts", "fonts", "*.woff2", only=set(KIT_FONTS))
    add_dir(ASSETS / "fonts", "fonts", "*-OFL.txt")

    themes, table = contrast_rows()
    files["brand-guide.html"] = guide_html(themes, table).encode("utf-8")
    files["brand-guide.md"] = guide_markdown(themes, table).encode("utf-8")
    files["USAGE.txt"] = USAGE.encode("utf-8")
    sums = "".join(f"{hashlib.sha256(files[name]).hexdigest()}  {name}\n" for name in sorted(files))
    files["SHA256SUMS.txt"] = sums.encode("utf-8")
    return files


def write_kit(path: Path):
    files = collect()
    path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for name in sorted(files):
            info = zipfile.ZipInfo(f"{ROOT}/{name}", FIXED_TIME)
            info.create_system = 3
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            z.writestr(info, files[name])
    return files


def main() -> int:
    files = write_kit(KIT)
    counts: dict[str, int] = {}
    for name in files:
        top = name.split("/")[0] if "/" in name else "(root)"
        if name.startswith("logos/"):
            top = "/".join(name.split("/")[:2])
        counts[top] = counts.get(top, 0) + 1
    for key in sorted(counts):
        print(f"{counts[key]:3d}  {key}")
    digest = hashlib.sha256(KIT.read_bytes()).hexdigest()
    print(f"{len(files)} files, {KIT.stat().st_size} bytes, sha256 {digest}")
    print(KIT.relative_to(REPO).as_posix())
    return 0


if __name__ == "__main__":
    sys.exit(main())
