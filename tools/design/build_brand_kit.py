"""Assemble design/dist/qubiqoin-brand-kit.zip.

The kit is a build output (design/dist/ is not tracked). Everything in it is
copied from design/assets/ or written by this script from the live tokens, so
the colour values and contrast ratios in the guide cannot drift from
design/assets/tokens.css.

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

BANNERS = ("og-image.png", "twitter-card.png", "github-social-preview.png", "readme-banner-dark.png", "readme-banner-light.png")
KIT_FONTS = ("space-grotesk-600.woff2", "space-grotesk-700.woff2", "inter-400.woff2", "inter-600.woff2", "jetbrains-mono-400.woff2")

BRAND_COLOURS = [
    ("QUBIQOIN Blue", "--brand-blue", "Primary colour: the mark, primary buttons, focus"),
    ("Blue, deep", "--brand-blue-deep", "Hover of primary actions, links on light"),
    ("Blue, deeper", "--brand-blue-deeper", "Pressed state"),
    ("Blue, light", "--brand-blue-light", "Accent and links on dark backgrounds"),
    ("Ink", "--brand-ink", "Text on light, elevated surface on dark"),
    ("White", "--brand-white", "Surfaces on light, text on dark"),
    ("Black", "--brand-black", "Page on dark"),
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
    ("Display", "Space Grotesk 700", "Headlines, the wordmark, large figures", "64 / 48 / 36 px, tracking -0.035 em"),
    ("Heading", "Space Grotesk 600 and 700", "Section titles", "28 / 22 px, tracking -0.02 em"),
    ("Interface", "Inter 400 and 600", "Body text, labels, controls", "18 / 16 / 14 / 13 / 12 px"),
    ("Numbers", "JetBrains Mono 400", "Amounts in tables, hashes, addresses", "14 / 12.5 px, tabular"),
]

USAGE = """QUBIQOIN BRAND KIT
==================

QUBIQOIN (ticker QBQ) runs on the QUBIQOIN Network. The base unit is the qubit.
Primary line:     Open money. Built to endure.
Supporting line:  Transparent digital cash for the quantum age.

This file is a usage guideline, not a licence. See the LICENSE files of the
QUBIQOIN repository for the terms that apply to the files themselves, and
fonts/*-OFL.txt for the fonts.


WHAT IS IN THE KIT
------------------
logos/svg/   Vector originals. Prefer these.
               qubiqoin-mark.svg                 one colour, takes the text colour (currentColor)
               qubiqoin-mark-blue.svg            QUBIQOIN Blue
               qubiqoin-mark-on-light.svg        ink, for light backgrounds
               qubiqoin-mark-on-dark.svg         white, for dark backgrounds
               qubiqoin-tile-blue.svg            app tile: white mark on blue (48 px and larger)
               qubiqoin-tile-small.svg           small tile for 16 to 32 px (favicons, small icons)
               qubiqoin-tile-light.svg / -dark   tile on white / on near-black
               qubiqoin-wordmark-light / -dark   mark + QUBIQOIN, for light / dark backgrounds
               qubiqoin-lockup-horizontal-*      mark + QUBIQOIN + primary line
logos/png/   The same artwork as PNG, with transparent backgrounds unless the
             name ends in -on-white or -on-black.
icons/       favicon.ico (16, 32, 48), qubiqoin.ico for Windows (16 to 256),
             apple-touch-icon.png (180), icon-192.png, icon-512.png,
             icon-maskable-512.png.
banners/     og-image.png 1200 x 630, twitter-card.png 1200 x 600,
             github-social-preview.png 1280 x 640, README banners 1280 x 320.
fonts/       The Latin files of Space Grotesk, Inter and JetBrains Mono used by
             brand-guide.html, with their SIL Open Font License texts.

In the file names, "light" and "dark" name the BACKGROUND the file is made for.
The word QUBIQOIN in the wordmark and lockups is stored as outlines; no font
has to be installed to use them.


COLOURS
-------
QUBIQOIN Blue  #2563eb     the mark, primary buttons, focus
Blue, deep     #1d4ed8     hover, links on light
Blue, deeper   #1e40af     pressed
Blue, light    #7aa7ff     accent and links on dark
Ink            #0b1222     text on light
White          #ffffff
Black          #000000     page on dark
Full tables with measured contrast ratios: brand-guide.html or brand-guide.md.


CLEAR SPACE
-----------
Keep a margin free of text, other logos and edges on every side of the mark.
The margin is the thickness of the ring: 12 units on the 64 unit grid, which
is 3/16 of the height of the mark's canvas (about 19 percent). The same
distance applies around the wordmark and the lockups, measured from the
outermost ink. The app tiles already contain their own margin.


MINIMUM SIZES
-------------
Mark                       16 px on screen, 5 mm in print
App tile                   16 px; use qubiqoin-tile-small.svg up to 32 px
Wordmark (mark + name)     20 px high on screen, 8 mm in print
Lockup with primary line   64 px high on screen, 20 mm in print
Below these sizes use the mark alone.


DO
--
- Use the supplied files, at any size at or above the minimum.
- Use the blue mark on light backgrounds, and the blue or the white mark on
  dark backgrounds.
- Use the one-colour mark (ink or white) where colour is not available.
- Keep at least 3:1 contrast between the mark and what is behind it.
- Write the name in capitals: QUBIQOIN. The ticker is QBQ.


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
        "# QUBIQOIN brand guide",
        "",
        "QUBIQOIN (QBQ), QUBIQOIN Network. Base unit: qubit.",
        "",
        "> Open money. Built to endure.",
        ">",
        "> Transparent digital cash for the quantum age.",
        "",
        "## Logo",
        "",
        "The mark is a letter Q built from two shapes on a 64 unit grid: a squared ring",
        "(outer square 52 with corner radius 20, counter 28 with corner radius 8, stroke 12)",
        "and a short diagonal bar that crosses the lower right corner. Use the files in",
        "`logos/`; rules for clear space, minimum sizes and use of the marks are in `USAGE.txt`.",
        "",
        "## Brand colours",
        "",
        "| Name | Value | Use |",
        "|---|---|---|",
    ]
    for name, token, use in BRAND_COLOURS:
        out.append(f"| {name} | `{value(light, token)}` | {use} |")
    out += ["", "## Colour roles", "", "Light is the default theme. Translucent values are given as written in the token file.", "",
            "| Role | Token | Light | Dark |", "|---|---|---|---|"]
    for name, token in ROLES:
        out.append(f"| {name} | `{token}` | `{value(light, token)}` | `{value(dark, token)}` |")
    out += ["", "## Contrast", "", "WCAG 2 contrast ratios, measured from the token file by `tools/design/contrast_check.py`.", "",
            "| Pairing | Light | Dark | Minimum |", "|---|---:|---:|---:|"]
    for label, lr, dr, need in table:
        out.append(f"| {label} | {lr:.2f} | {dr:.2f} | {need:.1f} |")
    out += ["", "White text on `#3b82f6` measures 3.68:1 and is not used for button text.", "",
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
    for name, token, use in BRAND_COLOURS:
        v = value(light, token)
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
<img src="logos/svg/qubiqoin-wordmark-light.svg" alt="QUBIQOIN" width="260" height="64">
<h1>Brand guide</h1>
<p class="lead">QUBIQOIN (QBQ), QUBIQOIN Network. Open money. Built to endure. Transparent digital cash for the quantum age.</p>

<h2>Logo</h2>
<p>The mark is a letter Q built from two shapes on a 64 unit grid: a squared ring (outer square 52 with corner radius 20, counter 28 with corner radius 8, stroke 12) and a short diagonal bar that crosses the lower right corner. Clear space, minimum sizes and the rules for using the marks are in USAGE.txt.</p>
<div class="logos">
<div class="panel light"><div class="row"><img src="logos/svg/qubiqoin-mark-blue.svg" alt="" width="96" height="96"><img src="logos/svg/qubiqoin-mark-on-light.svg" alt="" width="48" height="48"><img src="logos/svg/qubiqoin-tile-blue.svg" alt="" width="64" height="64"><img src="logos/svg/qubiqoin-tile-light.svg" alt="" width="64" height="64"><img src="logos/svg/qubiqoin-tile-small.svg" alt="" width="32" height="32"><img src="logos/svg/qubiqoin-tile-small.svg" alt="" width="16" height="16"></div><img src="logos/svg/qubiqoin-lockup-horizontal-light.svg" alt="QUBIQOIN lockup for light backgrounds" width="292" height="80"></div>
<div class="panel dark"><div class="row"><img src="logos/svg/qubiqoin-mark-blue.svg" alt="" width="96" height="96"><img src="logos/svg/qubiqoin-mark-on-dark.svg" alt="" width="48" height="48"><img src="logos/svg/qubiqoin-tile-blue.svg" alt="" width="64" height="64"><img src="logos/svg/qubiqoin-tile-dark.svg" alt="" width="64" height="64"><img src="logos/svg/qubiqoin-tile-small.svg" alt="" width="32" height="32"><img src="logos/svg/qubiqoin-tile-small.svg" alt="" width="16" height="16"></div><img src="logos/svg/qubiqoin-lockup-horizontal-dark.svg" alt="QUBIQOIN lockup for dark backgrounds" width="292" height="80"></div>
</div>

<h2>Brand colours</h2>
<div class="grid">{''.join(brand_cards)}</div>

<h2>Colour roles</h2>
<p>Light is the default theme. Translucent values are written as in the token file; the small square shows them over the surface.</p>
<table><thead><tr><th>Role</th><th>Token</th><th>Light</th><th>Dark</th></tr></thead><tbody>{''.join(role_rows)}</tbody></table>

<h2>Contrast</h2>
<p>WCAG 2 contrast ratios, measured from the token file. White text on #3b82f6 measures 3.68:1 and is not used for button text.</p>
<table><thead><tr><th>Pairing</th><th class="n">Light</th><th class="n">Dark</th><th class="n">Minimum</th></tr></thead><tbody>{''.join(contrast_rows_html)}</tbody></table>

<h2>Typography</h2>
<p class="d1">Open money. Built to endure.</p>
<p class="d2">Transparent digital cash for the quantum age</p>
<p class="d3">Inter carries the interface: body text, labels and controls, in regular and semibold.</p>
<p class="d4">0123456789  1,284,019.5274 QBQ  9f2c4a7de1b05863</p>
<table><thead><tr><th>Role</th><th>Typeface</th><th>Use</th><th>Sizes</th></tr></thead><tbody>{''.join(type_rows)}</tbody></table>
<p>Space Grotesk, Inter and JetBrains Mono are under the SIL Open Font License 1.1; the licence texts are in the fonts folder.</p>
</main>"""
    style = "\n".join(css + swatch_css)
    return ("<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n"
            "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n"
            "<title>QUBIQOIN brand guide</title>\n<style>\n" + style + "\n</style>\n</head>\n<body>\n" + body + "\n</body>\n</html>\n")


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
            files[f"{dest}/{p.name}"] = p.read_bytes()

    add_dir(ASSETS / "brand", "logos/svg", "*.svg")
    add_dir(ASSETS / "brand" / "png", "logos/png", "*.png")
    add_dir(ASSETS / "icons", "icons", "*.ico")
    add_dir(ASSETS / "icons", "icons", "*.png", only=None)
    for name in BANNERS:
        key = f"icons/{name}"
        if key not in files:
            raise SystemExit(f"missing banner {name}; run tools/design/build_brand.py")
        files[f"banners/{name}"] = files.pop(key)
    add_dir(ASSETS / "fonts", "fonts", "*.woff2", only=set(KIT_FONTS))
    add_dir(ASSETS / "fonts", "fonts", "*-OFL.txt")

    themes, table = contrast_rows()
    files["brand-guide.html"] = guide_html(themes, table).encode("utf-8")
    files["brand-guide.md"] = guide_markdown(themes, table).encode("utf-8")
    files["USAGE.txt"] = USAGE.encode("utf-8")
    sums = "".join(f"{hashlib.sha256(files[name]).hexdigest()}  {name}\n" for name in sorted(files))
    files["SHA256SUMS.txt"] = sums.encode("utf-8")
    return files


def main() -> int:
    files = collect()
    DIST.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(KIT, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for name in sorted(files):
            info = zipfile.ZipInfo(f"{ROOT}/{name}", FIXED_TIME)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            z.writestr(info, files[name])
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
