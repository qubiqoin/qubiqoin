"""A small, deterministic SVG rasteriser for the QUBIQOIN brand sources.

The brand SVGs are deliberately written in a narrow subset of SVG so that they
render identically everywhere and can be rasterised without a native graphics
library. This module supports exactly that subset and refuses anything else:

  elements   svg, g, path, circle, rect, title, desc
  geometry   path data M L H V C Q A Z (absolute and relative), circle, rect
             with rx/ry
  paint      solid fill (#rgb, #rrggbb, currentColor, none), fill-rule,
             fill-opacity / opacity on a shape or a group
  transform  translate, scale, rotate, matrix on g, path, circle and rect

Strokes, gradients, filters, text, images, <use> and CSS are not supported;
parse_svg raises ValueError when it meets one, so a brand file can never
silently render differently from what a browser shows.

Rendering is done by supersampling: on a canvas `ss` times larger than the
output (16 to 64 times for icons, 4 times for the largest images) the winding
number is computed exactly at every sample centre with a scanline pass, and
the coverage is then averaged with an exact box filter. Outlines on the pixel
grid therefore give pixels that are exactly full or exactly empty. Consecutive
shapes with the same paint are merged before the average is taken, so shapes
that touch do not leave a seam.

Dependencies: Pillow and numpy only.
"""
from __future__ import annotations

import math
import re
import xml.etree.ElementTree as ET
from dataclasses import dataclass, field
from pathlib import Path

import numpy as np
from PIL import Image

SVG_NS = "{http://www.w3.org/2000/svg}"
ARC_STEP_DEG = 0.5      # flattening step for arcs and circles
CURVE_SEGMENTS = 48     # flattening segments for one Bezier segment

Matrix = tuple[float, float, float, float, float, float]  # a b c d e f
IDENTITY: Matrix = (1.0, 0.0, 0.0, 1.0, 0.0, 0.0)


# ----------------------------------------------------------------- data model
@dataclass
class Shape:
    subpaths: list[np.ndarray]            # each N x 2, user units, already transformed
    fill: tuple[int, int, int] | str      # (r, g, b) or "currentColor"
    opacity: float = 1.0
    fill_rule: str = "nonzero"


@dataclass
class Document:
    min_x: float
    min_y: float
    width: float
    height: float
    shapes: list[Shape] = field(default_factory=list)
    title: str = ""

    @property
    def aspect(self) -> float:
        return self.width / self.height


# ------------------------------------------------------------------- matrices
def mat_mul(m: Matrix, n: Matrix) -> Matrix:
    """Return m * n (n is applied first)."""
    a, b, c, d, e, f = m
    a2, b2, c2, d2, e2, f2 = n
    return (
        a * a2 + c * b2,
        b * a2 + d * b2,
        a * c2 + c * d2,
        b * c2 + d * d2,
        a * e2 + c * f2 + e,
        b * e2 + d * f2 + f,
    )


def mat_apply(m: Matrix, pts: np.ndarray) -> np.ndarray:
    a, b, c, d, e, f = m
    x = pts[:, 0]
    y = pts[:, 1]
    return np.stack([a * x + c * y + e, b * x + d * y + f], axis=1)


_TRANSFORM_RE = re.compile(r"(translate|scale|rotate|matrix)\s*\(([^)]*)\)")
_NUM_RE = re.compile(r"[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")


def parse_transform(text: str | None) -> Matrix:
    if not text:
        return IDENTITY
    stripped = _TRANSFORM_RE.sub("", text).replace(",", " ").strip()
    if stripped:
        raise ValueError(f"unsupported transform: {text!r}")
    m = IDENTITY
    for name, args in _TRANSFORM_RE.findall(text):
        v = [float(x) for x in _NUM_RE.findall(args)]
        if name == "translate":
            tx, ty = (v + [0.0])[:2] if len(v) == 1 else v[:2]
            t = (1.0, 0.0, 0.0, 1.0, tx, ty)
        elif name == "scale":
            sx, sy = (v[0], v[0]) if len(v) == 1 else v[:2]
            t = (sx, 0.0, 0.0, sy, 0.0, 0.0)
        elif name == "rotate":
            ang = math.radians(v[0])
            cs, sn = math.cos(ang), math.sin(ang)
            t = (cs, sn, -sn, cs, 0.0, 0.0)
            if len(v) == 3:
                cx, cy = v[1], v[2]
                t = mat_mul(mat_mul((1, 0, 0, 1, cx, cy), t), (1, 0, 0, 1, -cx, -cy))
        else:
            if len(v) != 6:
                raise ValueError(f"matrix() needs six numbers: {text!r}")
            t = tuple(v)  # type: ignore[assignment]
        m = mat_mul(m, t)
    return m


# ---------------------------------------------------------------- path parsing
_CMD_RE = re.compile(r"([MmLlHhVvCcQqAaZz])|([-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?)")
_ARGC = {"M": 2, "L": 2, "H": 1, "V": 1, "C": 6, "Q": 4, "A": 7, "Z": 0}


def _arc_points(x1, y1, rx, ry, phi_deg, large, sweep, x2, y2):
    """Flatten an SVG elliptical arc (endpoint form) into points after (x1, y1)."""
    if rx == 0 or ry == 0 or (x1 == x2 and y1 == y2):
        return [(x2, y2)]
    rx, ry = abs(rx), abs(ry)
    phi = math.radians(phi_deg)
    cp, sp = math.cos(phi), math.sin(phi)
    dx, dy = (x1 - x2) / 2.0, (y1 - y2) / 2.0
    x1p = cp * dx + sp * dy
    y1p = -sp * dx + cp * dy
    lam = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry)
    if lam > 1:
        s = math.sqrt(lam)
        rx, ry = rx * s, ry * s
    num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p
    den = rx * rx * y1p * y1p + ry * ry * x1p * x1p
    coef = math.sqrt(max(0.0, num / den)) if den else 0.0
    if bool(large) == bool(sweep):
        coef = -coef
    cxp = coef * (rx * y1p / ry)
    cyp = coef * (-ry * x1p / rx)
    cx = cp * cxp - sp * cyp + (x1 + x2) / 2.0
    cy = sp * cxp + cp * cyp + (y1 + y2) / 2.0

    def ang(ux, uy, vx, vy):
        a = math.atan2(ux * vy - uy * vx, ux * vx + uy * vy)
        return a

    th1 = ang(1, 0, (x1p - cxp) / rx, (y1p - cyp) / ry)
    dth = ang((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry)
    if not sweep and dth > 0:
        dth -= 2 * math.pi
    elif sweep and dth < 0:
        dth += 2 * math.pi
    n = max(2, int(math.ceil(abs(math.degrees(dth)) / ARC_STEP_DEG)))
    pts = []
    for i in range(1, n + 1):
        t = th1 + dth * i / n
        ex, ey = rx * math.cos(t), ry * math.sin(t)
        pts.append((cp * ex - sp * ey + cx, sp * ex + cp * ey + cy))
    pts[-1] = (x2, y2)
    return pts


def parse_path(d: str) -> list[np.ndarray]:
    """Parse path data into closed subpaths (lists of points)."""
    tokens = [(m.group(1), m.group(2)) for m in _CMD_RE.finditer(d)]
    leftovers = _CMD_RE.sub("", d).replace(",", " ").strip()
    if leftovers:
        raise ValueError(f"unsupported path data near {leftovers[:20]!r}")
    subpaths: list[list[tuple[float, float]]] = []
    cur: list[tuple[float, float]] = []
    x = y = sx = sy = 0.0
    i = 0
    cmd = None
    while i < len(tokens):
        c, num = tokens[i]
        if c:
            cmd = c
            i += 1
            if cmd in "Zz":
                if cur:
                    subpaths.append(cur)
                cur = []
                x, y = sx, sy
                continue
        elif cmd is None:
            raise ValueError("path data must start with a command")
        up = cmd.upper()
        n = _ARGC[up]
        if n == 0:
            raise ValueError("numbers after Z in path data")
        args = []
        for _ in range(n):
            if i >= len(tokens) or tokens[i][0]:
                raise ValueError(f"path command {cmd} is missing numbers")
            args.append(float(tokens[i][1]))
            i += 1
        rel = cmd.islower()
        if up == "M":
            if cur:
                subpaths.append(cur)
            x, y = (x + args[0], y + args[1]) if rel else (args[0], args[1])
            sx, sy = x, y
            cur = [(x, y)]
            cmd = "l" if rel else "L"
        elif up == "L":
            x, y = (x + args[0], y + args[1]) if rel else (args[0], args[1])
            cur.append((x, y))
        elif up == "H":
            x = x + args[0] if rel else args[0]
            cur.append((x, y))
        elif up == "V":
            y = y + args[0] if rel else args[0]
            cur.append((x, y))
        elif up == "C":
            p = [(x + args[k], y + args[k + 1]) if rel else (args[k], args[k + 1]) for k in (0, 2, 4)]
            for s in range(1, CURVE_SEGMENTS + 1):
                t = s / CURVE_SEGMENTS
                u = 1 - t
                cur.append((
                    u ** 3 * x + 3 * u * u * t * p[0][0] + 3 * u * t * t * p[1][0] + t ** 3 * p[2][0],
                    u ** 3 * y + 3 * u * u * t * p[0][1] + 3 * u * t * t * p[1][1] + t ** 3 * p[2][1],
                ))
            x, y = p[2]
        elif up == "Q":
            p = [(x + args[k], y + args[k + 1]) if rel else (args[k], args[k + 1]) for k in (0, 2)]
            for s in range(1, CURVE_SEGMENTS + 1):
                t = s / CURVE_SEGMENTS
                u = 1 - t
                cur.append((
                    u * u * x + 2 * u * t * p[0][0] + t * t * p[1][0],
                    u * u * y + 2 * u * t * p[0][1] + t * t * p[1][1],
                ))
            x, y = p[1]
        elif up == "A":
            ex, ey = (x + args[5], y + args[6]) if rel else (args[5], args[6])
            cur.extend(_arc_points(x, y, args[0], args[1], args[2], args[3], args[4], ex, ey))
            x, y = ex, ey
    if cur:
        subpaths.append(cur)
    return [np.asarray(sp, dtype=np.float64) for sp in subpaths if len(sp) >= 3]


def circle_points(cx: float, cy: float, r: float) -> np.ndarray:
    n = int(round(360 / ARC_STEP_DEG))
    t = np.linspace(0.0, 2 * math.pi, n, endpoint=False)
    return np.stack([cx + r * np.cos(t), cy + r * np.sin(t)], axis=1)


def rect_points(x: float, y: float, w: float, h: float, rx: float, ry: float) -> np.ndarray:
    rx = min(rx, w / 2)
    ry = min(ry, h / 2)
    if rx <= 0 or ry <= 0:
        return np.asarray([(x, y), (x + w, y), (x + w, y + h), (x, y + h)], dtype=np.float64)
    d = (
        f"M{x + rx} {y}H{x + w - rx}A{rx} {ry} 0 0 1 {x + w} {y + ry}V{y + h - ry}"
        f"A{rx} {ry} 0 0 1 {x + w - rx} {y + h}H{x + rx}A{rx} {ry} 0 0 1 {x} {y + h - ry}"
        f"V{y + ry}A{rx} {ry} 0 0 1 {x + rx} {y}Z"
    )
    return parse_path(d)[0]


# ------------------------------------------------------------------ svg parsing
_HEX3 = re.compile(r"^#([0-9a-fA-F])([0-9a-fA-F])([0-9a-fA-F])$")
_HEX6 = re.compile(r"^#([0-9a-fA-F]{2})([0-9a-fA-F]{2})([0-9a-fA-F]{2})$")

_ALLOWED_ATTRS = {
    "svg": {"xmlns", "viewBox", "width", "height", "role", "aria-labelledby", "aria-label", "fill",
            "focusable", "aria-hidden"},
    "g": {"fill", "fill-rule", "opacity", "fill-opacity", "transform", "id", "class"},
    "path": {"d", "fill", "fill-rule", "opacity", "fill-opacity", "transform", "id", "class"},
    "circle": {"cx", "cy", "r", "fill", "opacity", "fill-opacity", "transform", "id", "class"},
    "rect": {"x", "y", "width", "height", "rx", "ry", "fill", "opacity", "fill-opacity", "transform",
             "id", "class"},
    "title": {"id"},
    "desc": {"id"},
}


def parse_color(text: str) -> tuple[int, int, int] | str | None:
    text = text.strip()
    if text == "none":
        return None
    if text == "currentColor":
        return "currentColor"
    m = _HEX6.match(text)
    if m:
        return tuple(int(g, 16) for g in m.groups())  # type: ignore[return-value]
    m = _HEX3.match(text)
    if m:
        return tuple(int(g * 2, 16) for g in m.groups())  # type: ignore[return-value]
    raise ValueError(f"unsupported colour: {text!r}")


def parse_svg(source: str | Path) -> Document:
    """Parse an SVG file (path) or SVG text into a Document."""
    if isinstance(source, Path) or (isinstance(source, str) and not source.lstrip().startswith("<")):
        text = Path(source).read_text(encoding="utf-8")
    else:
        text = source
    root = ET.fromstring(text)
    if root.tag != SVG_NS + "svg":
        raise ValueError("root element must be <svg> in the SVG namespace")
    vb = root.get("viewBox")
    if not vb:
        raise ValueError("the <svg> element needs a viewBox")
    min_x, min_y, width, height = (float(v) for v in vb.replace(",", " ").split())
    doc = Document(min_x, min_y, width, height)

    def walk(el, ctm: Matrix, fill, rule: str, opacity: float):
        tag = el.tag.replace(SVG_NS, "")
        if tag not in _ALLOWED_ATTRS:
            raise ValueError(f"unsupported element <{tag}>")
        for name in el.attrib:
            if name not in _ALLOWED_ATTRS[tag]:
                raise ValueError(f"unsupported attribute {name!r} on <{tag}>")
        if tag == "title":
            if not doc.title:
                doc.title = (el.text or "").strip()
            return
        if tag == "desc":
            return
        if tag != "svg":
            ctm = mat_mul(ctm, parse_transform(el.get("transform")))
        if el.get("fill") is not None:
            fill = parse_color(el.get("fill"))
        rule = el.get("fill-rule", rule)
        if rule not in ("nonzero", "evenodd"):
            raise ValueError(f"unsupported fill-rule {rule!r}")
        opacity *= float(el.get("opacity", "1")) * float(el.get("fill-opacity", "1"))
        if tag in ("svg", "g"):
            for child in el:
                walk(child, ctm, fill, rule, opacity)
            return
        if tag == "path":
            subpaths = parse_path(el.get("d", ""))
        elif tag == "circle":
            subpaths = [circle_points(float(el.get("cx", "0")), float(el.get("cy", "0")), float(el.get("r")))]
        else:
            rx = el.get("rx")
            ry = el.get("ry")
            rxv = float(rx) if rx is not None else (float(ry) if ry is not None else 0.0)
            ryv = float(ry) if ry is not None else rxv
            subpaths = [rect_points(float(el.get("x", "0")), float(el.get("y", "0")),
                                    float(el.get("width")), float(el.get("height")), rxv, ryv)]
        if fill is None or not subpaths:
            return
        doc.shapes.append(Shape([mat_apply(ctm, sp) for sp in subpaths], fill, opacity, rule))

    walk(root, IDENTITY, (0, 0, 0), "nonzero", 1.0)
    return doc


# -------------------------------------------------------------------- rendering
def _supersample(width: int, height: int) -> int:
    return int(max(4, min(64, math.ceil(4096 / max(width, height)))))


def _winding(polys: list[np.ndarray], x0: int, y0: int, x1: int, y1: int) -> np.ndarray:
    """Winding number at every sample centre of the window [x0, x1) x [y0, y1).

    A sample (i, j) stands for the point (i + 0.5, j + 0.5). For every scanline the
    crossings of the outline with the line through the sample centres are found
    exactly; a crossing at x adds +1 or -1 (by edge direction) to every sample whose
    centre lies at or to the right of x. No sample is counted that is not inside.
    """
    w, h = x1 - x0, y1 - y0
    diff = np.zeros((h, w + 1), dtype=np.int32)
    for pts in polys:
        ax, ay = pts[:, 0], pts[:, 1]
        bx, by = np.roll(ax, -1), np.roll(ay, -1)
        direction = np.where(by > ay, 1, -1)
        lo, hi = np.minimum(ay, by), np.maximum(ay, by)
        # Rows j whose centre line y = j + 0.5 satisfies lo <= y < hi (half-open).
        first = np.maximum(np.ceil(lo - 0.5).astype(np.int64), y0)
        last = np.minimum(np.ceil(hi - 0.5).astype(np.int64), y1)
        count = np.maximum(last - first, 0)
        total = int(count.sum())
        if total == 0:
            continue
        edge = np.repeat(np.arange(len(count)), count)
        offset = np.arange(total) - np.repeat(np.cumsum(count) - count, count)
        row = first[edge] + offset
        yc = row + 0.5
        t = (yc - ay[edge]) / (by[edge] - ay[edge])
        x = ax[edge] + t * (bx[edge] - ax[edge])
        col = np.clip(np.ceil(x - 0.5).astype(np.int64) - x0, 0, w)
        np.add.at(diff, (row - y0, col), direction[edge])
    return np.cumsum(diff, axis=1)[:, :w]


def _coverage(shapes: list[Shape], to_px: Matrix, width: int, height: int, ss: int) -> Image.Image:
    """Union coverage (mode L, 0..255) of shapes that share one paint."""
    big_w, big_h = width * ss, height * ss
    union = np.zeros((big_h, big_w), dtype=bool)
    for shape in shapes:
        polys = [mat_apply(to_px, sp) * ss for sp in shape.subpaths]
        # Work only inside the part of the canvas the shape can touch.
        sx0 = max(0, int(math.floor(min(p[:, 0].min() for p in polys))) - 1)
        sy0 = max(0, int(math.floor(min(p[:, 1].min() for p in polys))) - 1)
        sx1 = min(big_w, int(math.ceil(max(p[:, 0].max() for p in polys))) + 1)
        sy1 = min(big_h, int(math.ceil(max(p[:, 1].max() for p in polys))) + 1)
        if sx1 <= sx0 or sy1 <= sy0:
            continue
        winding = _winding(polys, sx0, sy0, sx1, sy1)
        if shape.fill_rule == "evenodd":
            union[sy0:sy1, sx0:sx1] |= (winding & 1).astype(bool)
        else:
            union[sy0:sy1, sx0:sx1] |= winding != 0
    big = Image.fromarray(union.astype(np.uint8) * 255, "L")
    return big.reduce(ss) if ss > 1 else big


def render(
    doc: Document,
    width: int,
    height: int | None = None,
    *,
    current_color: tuple[int, int, int] = (0, 0, 0),
    background: tuple[int, int, int, int] | None = None,
    box: tuple[float, float, float, float] | None = None,
    supersample: int | None = None,
) -> Image.Image:
    """Render a Document to an RGBA image of width x height pixels.

    `box` (x, y, w, h in output pixels) places the drawing inside a larger
    canvas; by default it fills the canvas. The viewBox is always scaled
    uniformly and centred in its box.
    """
    if height is None:
        height = int(round(width / doc.aspect))
    bx, by, bw, bh = box if box else (0.0, 0.0, float(width), float(height))
    scale = min(bw / doc.width, bh / doc.height)
    tx = bx + (bw - doc.width * scale) / 2 - doc.min_x * scale
    ty = by + (bh - doc.height * scale) / 2 - doc.min_y * scale
    to_px: Matrix = (scale, 0.0, 0.0, scale, tx, ty)
    ss = supersample or _supersample(width, height)

    out = np.zeros((height, width, 4), dtype=np.float64)  # premultiplied, 0..1
    if background is not None:
        a = background[3] / 255.0
        out[..., 0] = background[0] / 255.0 * a
        out[..., 1] = background[1] / 255.0 * a
        out[..., 2] = background[2] / 255.0 * a
        out[..., 3] = a

    groups: list[tuple[tuple, list[Shape]]] = []
    for shape in doc.shapes:
        rgb = current_color if shape.fill == "currentColor" else shape.fill
        key = (rgb, shape.opacity)
        if groups and groups[-1][0] == key:
            groups[-1][1].append(shape)
        else:
            groups.append((key, [shape]))

    for (rgb, opacity), shapes in groups:
        cov = np.asarray(_coverage(shapes, to_px, width, height, ss), dtype=np.float64) / 255.0
        alpha = cov * opacity
        inv = 1.0 - alpha
        for ch in range(3):
            out[..., ch] = rgb[ch] / 255.0 * alpha + out[..., ch] * inv
        out[..., 3] = alpha + out[..., 3] * inv

    a = out[..., 3]
    safe = np.where(a > 0, a, 1.0)
    rgba = np.empty((height, width, 4), dtype=np.uint8)
    for ch in range(3):
        rgba[..., ch] = np.clip(np.rint(out[..., ch] / safe * 255.0), 0, 255).astype(np.uint8)
    rgba[..., 3] = np.clip(np.rint(a * 255.0), 0, 255).astype(np.uint8)
    return Image.fromarray(rgba, "RGBA")


def render_file(path: str | Path, width: int, height: int | None = None, **kwargs) -> Image.Image:
    return render(parse_svg(Path(path)), width, height, **kwargs)


def selftest() -> None:
    """Checks that the rasteriser is exact where exactness can be stated."""
    svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">%s</svg>'
    # 1. An outline on the pixel grid gives only full and empty pixels.
    a = np.asarray(render(parse_svg(svg % '<path fill="#000000" d="M4 4H60V60H4Z"/>'), 16))[..., 3]
    assert set(np.unique(a).tolist()) == {0, 255} and int((a == 255).sum()) == 14 * 14, "grid-aligned square"
    # 2. An edge through the middle of a pixel gives half coverage on both sides.
    a = np.asarray(render(parse_svg(svg % '<path fill="#000000" d="M6 6H58V58H6Z"/>'), 16))[..., 3]
    assert a[8, 1] == a[8, 14] == a[1, 8] == a[14, 8] == 128, "half-pixel edges"
    # 3. A circle is symmetric and has the right area.
    for size in (16, 64, 256):
        a = np.asarray(render(parse_svg(svg % '<circle fill="#000000" cx="32" cy="32" r="26"/>'), size))[..., 3].astype(np.int64)
        assert (a == a[:, ::-1]).all() and (a == a[::-1]).all() and (a == a.T).all(), "circle symmetry"
        area, exact = a.sum() / 255.0, math.pi * (26.0 * size / 64.0) ** 2
        assert abs(area - exact) / exact < 2e-4, f"circle area at {size}px: {area} vs {exact}"
    # 4. Fill rules: a ring drawn as two same-direction circles.
    ring = '<path fill="#000000" fill-rule="%s" d="M4 32A28 28 0 1 1 60 32A28 28 0 1 1 4 32ZM20 32A12 12 0 1 1 44 32A12 12 0 1 1 20 32Z"/>'
    assert np.asarray(render(parse_svg(svg % (ring % "evenodd")), 64))[32, 32, 3] == 0, "evenodd leaves the hole"
    assert np.asarray(render(parse_svg(svg % (ring % "nonzero")), 64))[32, 32, 3] == 255, "nonzero fills the hole"
    # 5. Anything outside the supported subset is refused.
    for bad in ('<path stroke="#000000" d="M0 0H9"/>', '<text>Q</text>', '<path fill="url(#g)" d="M0 0H9V9Z"/>'):
        try:
            parse_svg(svg % bad)
        except ValueError:
            continue
        raise AssertionError(f"accepted unsupported SVG: {bad}")
    print("svgraster self-test: ok")


if __name__ == "__main__":
    selftest()
