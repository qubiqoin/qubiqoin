"""Draw the shared desktop, installer, website, Chrome and social artwork.

python -m pip install resvg-py==0.5.0 "fonttools[woff]==4.69.1"
python tools/design/build_brand.py
"""
from __future__ import annotations

import math
import random
import struct
from pathlib import Path

import resvg_py
import textpath

ROOT = Path(__file__).resolve().parents[2]
ASSETS = ROOT / "design" / "assets"
LOGOS = ASSETS / "brand"
ICONS = ASSETS / "icons"
CARDS = ICONS
INK = "#0b0b0d"
ICE = "#ffffff"
SCARLET = "#ff3046"
CRIMSON = "#d90927"
RED = "#ed142e"
ICON_BLACK = "#000000"

# The open lower-right corner lets the detached diagonal remain clear in one colour.
RING = ("M56 43L44 31V24Q44 23 43 22.4L31 15.6Q30 15 29 15.6L17 22.4Q16 23 16 24V38"
        "Q16 39 17 39.6L29 46.4Q30 47 31 46.4L33 45.3L42.5 54.8L35 59.1Q30 62 25 59.1"
        "L7 48.9Q2 46 2 40.5V21.5Q2 16 7 13.1L25 2.9Q30 0 35 2.9L53 13.1Q58 16 58 21.5"
        "V37.8Q58 41 56 43Z")
TAIL = "M25 25H33L62 54V62H54L25 33Z"

def svg(body, w=64, h=64, title="QBQ"):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" '
            f'role="img" aria-label="{title}">\n<title>{title}</title>\n{body}\n</svg>\n')


def mark(ring, tail=None):
    return f'<path d="{RING}" fill="{ring}"/>\n<path d="{TAIL}" fill="{tail or ring}"/>'


def lettering(color):
    return text("QBQ", "display-700", 56, 0, 42, color, -.054)


def lockup(dark):
    return mark(SCARLET, ICE) + group(lettering(ICE), 77, 10) if dark else (
        mark(CRIMSON, INK) + group(lettering(INK), 77, 10))


def group(body, x, y, scale=1):
    return f'<g transform="translate({x} {y}) scale({scale})">{body}</g>'


def text(title, face, size, x, baseline, color, spacing=0):
    path, _ = textpath.text_path(title, face, size, x, baseline, spacing)
    return f'<path d="{path}" fill="{color}"/>'


def png(source, width):
    return resvg_py.svg_to_bytes(svg_string=source, width=width, skip_system_fonts=True)


def ico(images):
    # Each image has its own native raster size. PNG-backed ICO works on modern Windows.
    offset = 6 + 16 * len(images)
    directory = struct.pack("<HHH", 0, 1, len(images))
    for size, payload in images.items():
        directory += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(payload), offset)
        offset += len(payload)
    return directory + b"".join(images.values())


def tile(bg=INK, ring=SCARLET, tail=ICE, radius=14, scale=.75):
    edge = round(32 * (1 - scale), 6)
    return svg(f'<rect width="64" height="64" rx="{radius}" fill="{bg}"/>' +
               group(mark(ring, tail), edge, edge, scale))


def desktop_coin(small=False):
    # The shell adds its own arrow at bottom left. Keep the Q and its tail
    # entirely inside the coin. At small sizes a rim costs too much contrast.
    face = ('<circle cx="32" cy="32" r="31.75" fill="#ed1430"/>' if small else
            '<defs><linearGradient id="scarlet" x1="15%" x2="85%" y1="0%" y2="100%">'
            '<stop stop-color="#ff394b"/><stop offset="1" stop-color="#e40623"/>'
            '</linearGradient></defs>\n'
            '<circle cx="32" cy="32" r="31.75" fill="#c60021"/>\n'
            '<circle cx="32" cy="31.45" r="31.25" fill="#ff4755"/>\n'
            '<circle cx="32" cy="32" r="30.4" fill="url(#scarlet)"/>')
    return svg(face + "\n" + group(mark(ICE), 11, 10.4, .67))


def desktop_icons():
    # Include native Explorer and taskbar sizes at intermediate DPI settings.
    sizes = (16, 20, 24, 28, 32, 40, 48, 56, 60, 64, 72, 80, 96, 128, 192, 256)
    small, large = desktop_coin(small=True), desktop_coin()
    windows = {n: png(small if n <= 32 else large, n) for n in sizes}
    (ICONS / "qubiqoin.ico").write_bytes(ico(windows))
    (ICONS / "qbq-coin-192.png").write_bytes(windows[192])
    (ICONS / "qbq-coin.svg").write_text(large, encoding="utf-8", newline="\n")


def app_icons():
    desktop_icons()
    # Browsers and installed web apps use their own tile and maskable assets.
    tiny = tile(ICON_BLACK, radius=10, scale=.92)
    large = tile(ICON_BLACK, radius=12, scale=.86)
    (LOGOS / "qubiqoin-tile-small.svg").write_text(tiny, encoding="utf-8", newline="\n")
    (ICONS / "favicon.svg").write_text(tiny, encoding="utf-8", newline="\n")

    favicons = {n: png(tiny, n) for n in (16, 32, 48)}
    (ICONS / "favicon.ico").write_bytes(ico(favicons))
    for size, payload in favicons.items():
        (ICONS / f"favicon-{size}.png").write_bytes(payload)
    for size in (128, 192):
        (ICONS / f"icon-{size}.png").write_bytes(png(large, size))
    (ICONS / "icon-512.png").write_bytes(png(large, 512))
    (ICONS / "icon-maskable-512.png").write_bytes(png(tile(ICON_BLACK, radius=0, scale=.58), 512))
    (ICONS / "apple-touch-icon.png").write_bytes(png(tile(ICON_BLACK, radius=0, scale=.86), 180))


def logos():
    originals = {
        "mark": svg(mark("currentColor")),
        "mark-blue": svg(mark(RED)),
        "mark-on-light": svg(mark(CRIMSON, INK)),
        "mark-on-dark": svg(mark(SCARLET, ICE)),
        "mark-white": svg(mark("#ffffff")),
        "mark-ink": svg(mark(INK)),
        "tile-dark": tile(),
        "tile-light": tile("#f8f8fa", CRIMSON, INK),
        "tile-blue": tile(RED, "#ffffff", "#141416"),
    }
    for theme in ("dark", "light"):
        dark = theme == "dark"
        originals["wordmark-" + theme] = svg(lettering(ICE if dark else "#101013"), 118, 54)
        originals["lockup-horizontal-" + theme] = svg(lockup(dark), 196, 64)
    for name, content in originals.items():
        (LOGOS / f"qubiqoin-{name}.svg").write_text(content, encoding="utf-8", newline="\n")
        if name == "mark":
            continue
        if name in ("mark-blue", "mark-ink", "mark-white"):
            widths = (16, 32, 48, 64, 128, 192, 256, 512, 1024)
        elif name.startswith("mark"):
            widths = (256, 1024)
        elif name.startswith("tile"):
            widths = (256, 512, 1024)
        else:
            widths = (1200,) if name.startswith("wordmark") else (1600,)
            bg, suffix = (INK, "black") if name.endswith("dark") else ("#ffffff", "white")
            w, h = (118, 54) if name.startswith("wordmark") else (196, 64)
            framed = svg(f'<rect width="{w+48}" height="{h+48}" fill="{bg}"/>' +
                         group(content[content.index("</title>")+8:content.rindex("</svg>")], 24, 24), w+48, h+48)
            (LOGOS / "png" / f"qubiqoin-{name}-{widths[0]}-on-{suffix}.png").write_bytes(png(framed, widths[0]))
        for width in widths:
            (LOGOS / "png" / f"qubiqoin-{name}-{width}.png").write_bytes(png(content, width))


def artwork(w, h, dark=True, avatar=False):
    """A latitude mesh on a tilted globe, with paths crossing its horizon."""
    compact = h == 320
    bg = INK if dark else "#f8f8fa"
    ink = ICE if dark else "#101013"
    accent = SCARLET if dark else CRIMSON
    ruby = "#ec0027" if dark else RED
    x, y = ((w / 2, h / 2) if avatar else (w - 258, h / 2) if compact else (w * .805, h / 2))
    r = h * .71 if compact else h * .365 if avatar else w * .168
    pieces = [
        f'<rect width="{w}" height="{h}" fill="{bg}"/>',
        f'<defs><radialGradient id="aura"><stop stop-color="{accent}" stop-opacity=".28"/>'
        f'<stop offset=".58" stop-color="{ruby}" stop-opacity=".12"/>'
        f'<stop offset="1" stop-color="{bg}" stop-opacity="0"/></radialGradient>'
        f'<linearGradient id="horizon" x2="0.7" y2="1"><stop stop-color="{accent}"/>'
        f'<stop offset=".48" stop-color="{ruby}"/><stop offset="1" stop-color="{accent}"/></linearGradient></defs>',
        f'<circle cx="{x}" cy="{y}" r="{r*2.35}" fill="url(#aura)"/>',
    ]
    if avatar:
        pieces.append(group(mark(SCARLET, ICE), w * .145, h * .145, .71 * w / 64))
        return svg("".join(pieces), w, h)
    rng = random.Random(1312)
    for _ in range(180):
        px, py = rng.uniform(w * (.5 if compact else .56), w), rng.uniform(0, h)
        pieces.append(f'<circle cx="{px}" cy="{py}" r="{rng.uniform(.5,1.6)}" fill="{accent}" opacity="{rng.uniform(.12,.6)}"/>')
    # Globe drawn with projected parallels and meridians. Occlude the far hemisphere.
    mesh = []
    tilt = .31
    for mode in ("meridian", "parallel"):
        count = 42 if mode == "meridian" else 30
        for n in range(count):
            path = []
            previous = False
            for step in range(161):
                if mode == "meridian":
                    lat, lon = (step / 160 - .5) * math.pi, 2 * math.pi * n / count
                else:
                    lat, lon = (n / count - .5) * math.pi, 2 * math.pi * step / 160
                u, v, z = math.sin(lon) * math.cos(lat), math.sin(lat), math.cos(lon) * math.cos(lat)
                top = v * math.cos(tilt) - z * math.sin(tilt)
                visible = z * math.cos(tilt) + v * math.sin(tilt) > 0
                if visible:
                    path.append(f'{"L" if previous else "M"}{u*r:.2f} {-top*r:.2f}')
                previous = visible
            if path:
                mesh.append(f'<path d="{"".join(path)}"/>')
    pieces.append(f'<g transform="translate({x} {y}) rotate(26)" fill="none" stroke="url(#horizon)" '
                  f'stroke-width=".95" opacity="{.39 if dark else .28}">{"".join(mesh)}</g>')
    pieces.append(f'<circle cx="{x}" cy="{y}" r="{r}" fill="none" stroke="url(#horizon)" opacity=".66"/>')
    for angle in (-32, 32, -57):
        pieces.append(f'<g transform="translate({x} {y}) rotate({angle})">'
                      f'<ellipse rx="{r*1.55}" ry="{r*.58}" fill="none" stroke="{accent}" opacity=".46"/>')
        for phase in [1.1, 3.95]:
            tx, ty = math.cos(phase) * r * 1.55, math.sin(phase) * r * .58
            pieces.append(f'<circle cx="{tx}" cy="{ty}" r="8" fill="{accent}" opacity=".15"/>'
                          f'<circle cx="{tx}" cy="{ty}" r="3" fill="{accent}"/>')
        pieces.append('</g>')
    pieces.append(f'<circle cx="{x}" cy="{y}" r="{r*.47}" fill="{bg}" stroke="{accent}" stroke-opacity=".6"/>')
    pieces.append(group(mark(accent, ink if dark else INK), x - r * .31, y - r * .31, r * .62 / 64))
    if compact:
        pieces.append(group(lockup(dark), 64, 68, 1.80))
        pieces.append(text("QBQ   /   Built for today. Aiming for 1,000 years.", "display-600", 32, 72, 243, accent, -.022))
    else:
        pieces.append(group(lockup(dark), 72, 70, 1.12))
        pieces.append(text("Built for today.", "display-700", w * .045, 71, h / 2 - 6, ink, -.045))
        pieces.append(text("Aiming for 1,000 years.", "display-700", w * .045, 71, h / 2 + 72, accent, -.05))
        pieces.append(text("QBQ   /   POST-QUANTUM SIGNATURES", "mono-400", 20, 76, h - 72, ink, .06))
    return svg("".join(pieces), w, h)


def github_profiles():
    # Keep even the detached diagonal inside the inscribed profile circle.
    # The outermost corner (62, 62) is 30 * sqrt(2) units from the center.
    for name, background, ring, tail, scale in (
        ("dark", "#0b0b0d", SCARLET, ICE, .66),
        ("light", "#ffffff", CRIMSON, "#131315", .66),
        ("red", SCARLET, "#0b0b0d", "#0b0b0d", .66),
        ("wide", "#0b0b0d", SCARLET, ICE, .56),
    ):
        assert scale * 30 * math.sqrt(2) < 28.1
        source = tile(background, ring, tail, radius=0, scale=scale)
        for size in (512, 1024):
            payload = png(source, size)
            (LOGOS / "png" / f"qubiqoin-github-{name}-{size}.png").write_bytes(payload)
            if name == "dark" and size == 1024:
                (CARDS / "github-avatar.png").write_bytes(payload)


def social():
    for name, w, h in (("og-image", 1200, 630), ("twitter-card", 1200, 600), ("github-social-preview", 1280, 640),
                       ("readme-banner-dark", 1280, 320), ("readme-banner-light", 1280, 320)):
        source = artwork(w, h, dark=not name.endswith("light"))
        payload = png(source, w)
        (CARDS / (name + ".png")).write_bytes(payload)
        print(name, w, h, len(payload))


if __name__ == "__main__":
    for path in (LOGOS / "png", ICONS, CARDS):
        path.mkdir(parents=True, exist_ok=True)
    logos()
    app_icons()
    social()
    github_profiles()
