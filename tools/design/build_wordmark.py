"""Generate the wordmark and lockup SVGs from the mark and the bundled fonts.

The mark itself (design/assets/brand/qubiqoin-mark.svg) is hand-written
geometry and is the single source of truth: this script reads its two paths
and never redraws them. The word QUBIQOIN and the primary line are converted
to outlines with tools/design/textpath.py, so the generated files carry no
font dependency and render the same in every viewer.

Outputs (design/assets/brand/):
  qubiqoin-wordmark-light.svg            mark + QUBIQOIN, for light backgrounds
  qubiqoin-wordmark-dark.svg             mark + QUBIQOIN, for dark backgrounds
  qubiqoin-lockup-horizontal-light.svg   mark + QUBIQOIN + primary line, light backgrounds
  qubiqoin-lockup-horizontal-dark.svg    mark + QUBIQOIN + primary line, dark backgrounds

Run:  python tools/design/build_wordmark.py
"""
from __future__ import annotations

import math
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import svgraster  # noqa: E402
import textpath  # noqa: E402

REPO = Path(__file__).resolve().parents[2]
BRAND = REPO / "design" / "assets" / "brand"

NAME = "QUBIQOIN"
PRIMARY_LINE = "Open money. Built to endure."

# Layout, in units of the mark's 64 x 64 grid.
GRID = 64
MARGIN = 4              # the mark's own margin; reused on the right of the word
WORD_X = 72             # left edge of the word: 12 units (one ring stroke) after the tail
WORD_FONT = "display-700"
WORD_TRACKING = 0.02    # em
# Wordmark: the cap height equals the counter of the Q (28) and sits on its lines.
WORDMARK_CAP = 28
WORDMARK_BASELINE = 44
# Lockup: word and primary line share one measure and are centred on the grid.
LOCKUP_CAP = 24
LOCKUP_BASELINE = 36
LINE_FONT = "sans-400"
LINE_TRACKING = 0.01
LINE_BASELINE = 52

PALETTES = {
    # for light backgrounds
    "light": {"mark": "#2563eb", "word": "#0b1222", "line": "#475569"},
    # for dark backgrounds (use qubiqoin-mark-on-dark.svg where a one-colour white mark is needed)
    "dark": {"mark": "#2563eb", "word": "#ffffff", "line": "#a9b4c8"},
}


def mark_paths() -> list[str]:
    """The path data of the hand-written mark, in document order."""
    text = (BRAND / "qubiqoin-mark.svg").read_text(encoding="utf-8")
    paths = re.findall(r'<path d="([^"]+)"', text)
    if len(paths) != 2:
        raise SystemExit("qubiqoin-mark.svg must contain exactly two paths (ring and tail)")
    return paths


def ink_bounds(d: str) -> tuple[float, float, float, float]:
    xs: list[float] = []
    ys: list[float] = []
    for sp in svgraster.parse_path(d):
        xs.extend(sp[:, 0].tolist())
        ys.extend(sp[:, 1].tolist())
    return min(xs), min(ys), max(xs), max(ys)


def word_outline(cap: float, baseline: float) -> tuple[str, float]:
    """QUBIQOIN as path data with its ink starting at WORD_X; returns (d, right ink edge)."""
    face = textpath.face(WORD_FONT)
    size = cap * face.upm / face.cap_height
    probe, _ = textpath.text_path(NAME, WORD_FONT, size, 0.0, baseline, WORD_TRACKING, digits=4)
    left = ink_bounds(probe)[0]
    d, _ = textpath.text_path(NAME, WORD_FONT, size, WORD_X - left, baseline, WORD_TRACKING)
    return d, ink_bounds(d)[2]


def line_outline(right_edge: float) -> str:
    """The primary line, sized so that its ink spans exactly WORD_X .. right_edge."""
    target = right_edge - WORD_X
    size = 10.0
    for _ in range(6):  # ink width is linear in size, so this converges at once
        probe, _ = textpath.text_path(PRIMARY_LINE, LINE_FONT, size, 0.0, LINE_BASELINE, LINE_TRACKING, digits=4)
        x0, _, x1, _ = ink_bounds(probe)
        size *= target / (x1 - x0)
    probe, _ = textpath.text_path(PRIMARY_LINE, LINE_FONT, size, 0.0, LINE_BASELINE, LINE_TRACKING, digits=4)
    left = ink_bounds(probe)[0]
    d, _ = textpath.text_path(PRIMARY_LINE, LINE_FONT, size, WORD_X - left, LINE_BASELINE, LINE_TRACKING)
    return d


def svg_document(width: int, label: str, groups: list[tuple[str, list[str]]]) -> str:
    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {GRID}" role="img" aria-label="{label}">',
        f"  <title>{label}</title>",
    ]
    for fill, paths in groups:
        out.append(f'  <g fill="{fill}">')
        out.extend(f'    <path d="{d}"/>' for d in paths)
        out.append("  </g>")
    out.append("</svg>")
    return "\n".join(out) + "\n"


def build() -> list[Path]:
    ring, tail = mark_paths()
    written: list[Path] = []

    word, right = word_outline(WORDMARK_CAP, WORDMARK_BASELINE)
    width = int(math.ceil(right + MARGIN))
    for theme, pal in PALETTES.items():
        path = BRAND / f"qubiqoin-wordmark-{theme}.svg"
        path.write_text(
            svg_document(width, NAME, [(pal["mark"], [ring, tail]), (pal["word"], [word])]),
            encoding="utf-8", newline="\n",
        )
        written.append(path)

    word, right = word_outline(LOCKUP_CAP, LOCKUP_BASELINE)
    line = line_outline(right)
    width = int(math.ceil(right + MARGIN))
    label = f"{NAME}. {PRIMARY_LINE}"
    for theme, pal in PALETTES.items():
        path = BRAND / f"qubiqoin-lockup-horizontal-{theme}.svg"
        path.write_text(
            svg_document(width, label, [(pal["mark"], [ring, tail]), (pal["word"], [word]), (pal["line"], [line])]),
            encoding="utf-8", newline="\n",
        )
        written.append(path)
    return written


if __name__ == "__main__":
    for p in build():
        print("wrote", p.relative_to(REPO).as_posix())
