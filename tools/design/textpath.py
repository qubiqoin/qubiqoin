"""Text to outlines, from the bundled WOFF2 fonts.

Used for two things:
  * the wordmark and lockup SVGs, where the word QUBIQOIN is stored as plain
    path data so the files have no font dependency;
  * text in the raster outputs (social cards, banners), so that every raster
    is drawn by the same rasteriser from the same bundled fonts.

Layout is deliberately simple and fully specified: one line, left to right,
advance widths from `hmtx`, pair kerning from the `kern` feature of `GPOS`
(pair-adjustment lookups, formats 1 and 2, directly or through an extension
lookup), plus an optional tracking value. There is no shaping engine, so no
ligatures, no contextual alternates and no complex scripts. That is enough
for the Latin brand lines this module is used for.

Dependencies: fontTools with brotli (WOFF2).
"""
from __future__ import annotations

from functools import lru_cache
from pathlib import Path

from fontTools.pens.basePen import BasePen
from fontTools.ttLib import TTFont

REPO = Path(__file__).resolve().parents[2]
FONT_DIR = REPO / "design" / "assets" / "fonts"

FONTS = {
    "display-700": "space-grotesk-700.woff2",
    "display-600": "space-grotesk-600.woff2",
    "sans-400": "inter-400.woff2",
    "sans-600": "inter-600.woff2",
    "mono-400": "jetbrains-mono-400.woff2",
}


class Face:
    def __init__(self, key: str):
        if key not in FONTS:
            raise KeyError(f"unknown font key {key!r}; known: {sorted(FONTS)}")
        self.key = key
        self.path = FONT_DIR / FONTS[key]
        self.font = TTFont(str(self.path))
        self.upm = self.font["head"].unitsPerEm
        self.cmap = self.font.getBestCmap()
        self.glyphs = self.font.getGlyphSet()
        self.hmtx = self.font["hmtx"]
        os2 = self.font["OS/2"]
        self.cap_height = getattr(os2, "sCapHeight", 0) or 0
        self.x_height = getattr(os2, "sxHeight", 0) or 0
        self.ascent = self.font["hhea"].ascent
        self.descent = self.font["hhea"].descent
        self._kern_lookups = self._collect_kern_lookups()
        self._kern_cache: dict[tuple[str, str], int] = {}

    def _collect_kern_lookups(self):
        if "GPOS" not in self.font:
            return []
        table = self.font["GPOS"].table
        if not table.FeatureList or not table.LookupList:
            return []
        indices: list[int] = []
        for record in table.FeatureList.FeatureRecord:
            if record.FeatureTag == "kern":
                for idx in record.Feature.LookupListIndex:
                    if idx not in indices:
                        indices.append(idx)
        lookups = []
        for idx in sorted(indices):
            lookup = table.LookupList.Lookup[idx]
            subtables = []
            for st in lookup.SubTable:
                if lookup.LookupType == 9:
                    st = st.ExtSubTable
                if type(st).__name__ == "PairPos":
                    subtables.append(st)
            if subtables:
                lookups.append(subtables)
        return lookups

    def kern(self, left: str, right: str) -> int:
        """Horizontal pair adjustment between two glyph names, in font units."""
        key = (left, right)
        if key in self._kern_cache:
            return self._kern_cache[key]
        total = 0
        for subtables in self._kern_lookups:
            for st in subtables:
                glyphs = st.Coverage.glyphs
                if left not in glyphs:
                    continue
                if st.Format == 1:
                    pair_set = st.PairSet[glyphs.index(left)]
                    hit = next((r for r in pair_set.PairValueRecord if r.SecondGlyph == right), None)
                    if hit is None:
                        continue
                    if hit.Value1 is not None:
                        total += getattr(hit.Value1, "XAdvance", 0) or 0
                    break
                class1 = st.ClassDef1.classDefs.get(left, 0)
                class2 = st.ClassDef2.classDefs.get(right, 0)
                record = st.Class1Record[class1].Class2Record[class2]
                if record.Value1 is not None:
                    total += getattr(record.Value1, "XAdvance", 0) or 0
                break
        self._kern_cache[key] = total
        return total

    def glyph_name(self, ch: str) -> str:
        name = self.cmap.get(ord(ch))
        if name is None:
            raise ValueError(f"{self.path.name} has no glyph for {ch!r}")
        return name


@lru_cache(maxsize=None)
def face(key: str) -> Face:
    return Face(key)


class _PathPen(BasePen):
    """Collects an outline as absolute SVG path data, scaled and flipped."""

    def __init__(self, glyph_set, scale: float, dx: float, dy: float, digits: int):
        super().__init__(glyph_set)
        self.scale = scale
        self.dx = dx
        self.dy = dy
        self.digits = digits
        self.parts: list[str] = []

    def _pt(self, pt) -> str:
        x = round(pt[0] * self.scale + self.dx, self.digits)
        y = round(-pt[1] * self.scale + self.dy, self.digits)
        return f"{_fmt(x)} {_fmt(y)}"

    def _moveTo(self, pt):
        self.parts.append("M" + self._pt(pt))

    def _lineTo(self, pt):
        self.parts.append("L" + self._pt(pt))

    def _curveToOne(self, p1, p2, p3):
        self.parts.append("C" + self._pt(p1) + " " + self._pt(p2) + " " + self._pt(p3))

    def _qCurveToOne(self, p1, p2):
        self.parts.append("Q" + self._pt(p1) + " " + self._pt(p2))

    def _closePath(self):
        self.parts.append("Z")

    def _endPath(self):
        self.parts.append("Z")


def _fmt(value: float) -> str:
    text = f"{value:.4f}".rstrip("0").rstrip(".")
    return "0" if text in ("-0", "") else text


def measure(text: str, font_key: str, size: float, tracking: float = 0.0) -> float:
    """Advance width of one line. `tracking` is in em (0.02 = 2 percent of the size)."""
    f = face(font_key)
    scale = size / f.upm
    names = [f.glyph_name(ch) for ch in text]
    width = 0.0
    for i, name in enumerate(names):
        width += f.hmtx[name][0] * scale
        if i + 1 < len(names):
            width += f.kern(name, names[i + 1]) * scale + tracking * size
    return width


def text_path(
    text: str,
    font_key: str,
    size: float,
    x: float = 0.0,
    baseline: float = 0.0,
    tracking: float = 0.0,
    anchor: str = "start",
    digits: int = 2,
) -> tuple[str, float]:
    """Return (path data, advance width) for one line of text.

    `x` is the pen start for anchor "start", the centre for "middle" and the
    right edge for "end". `baseline` is the y coordinate of the baseline
    (y grows downwards, as in SVG).
    """
    f = face(font_key)
    scale = size / f.upm
    width = measure(text, font_key, size, tracking)
    if anchor == "middle":
        x -= width / 2
    elif anchor == "end":
        x -= width
    elif anchor != "start":
        raise ValueError("anchor must be start, middle or end")
    names = [f.glyph_name(ch) for ch in text]
    parts: list[str] = []
    pen_x = x
    for i, name in enumerate(names):
        pen = _PathPen(f.glyphs, scale, pen_x, baseline, digits)
        f.glyphs[name].draw(pen)
        parts.extend(pen.parts)
        pen_x += f.hmtx[name][0] * scale
        if i + 1 < len(names):
            pen_x += f.kern(name, names[i + 1]) * scale + tracking * size
    return "".join(parts), width


def cap_height(font_key: str, size: float) -> float:
    f = face(font_key)
    return f.cap_height * size / f.upm


def x_height(font_key: str, size: float) -> float:
    f = face(font_key)
    return f.x_height * size / f.upm
