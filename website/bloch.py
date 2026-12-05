"""The still picture of the hero object: the Bloch sphere of shared/coin3d.js at the moment its
motion starts, as inline SVG. Python standard library only.

It is what a visitor sees without WebGL, with effects off (data-fx="low"), with reduced motion,
on a phone, and for the moment before the first 3D frame. The geometry is computed here from the
same numbers as coin3d.js (its BLOCH object and the constants of its shader: keep them in step),
so the 3D scene takes over without a jump. No colour is written here: every element and every
gradient carries a class, and site.css gives it a design token, so the picture follows the light
and dark themes like the rest of the page. The mark is the brand file's own path data
(design/assets/brand/qubiqoin-mark.svg), placed and scaled, never redrawn.

    svg(mark_paths) -> str       mark_paths: the "d" strings of the mark, on its 64-unit grid
"""
import math

# coin3d.js, BLOCH
ELEVATION = 0.3
THETA, NUTATION, NUTATION_MS = 0.7, 0.12, 41000
PHI0, PRECESSION_MS = 0.9, 26000
TRAIL, TRAIL_STEP_MS = 32, 300
RADIUS = 0.34
MARK = 0.24
CLEAR_UNITS = 51.6
LATTICE_EDGE = 0.48 / RADIUS
# coin3d.js, the shader
STEP = math.pi / 6
CLEAR_FADE = 0.1
MERIDIAN_END = 0.31            # cosine of the latitude where the meridians stop
HIGHLIGHT = (-0.6227, 0.7825)      # direction of the bright arc inside the edge; the glow is opposite
ARC_R, ARC_W = 0.925, 0.03
KET_H, KET_Y = 0.085, 1.17
SHADOW_Y, SHADOW_RX, SHADOW_RY = -1.36, 0.6, 0.07
LATTICE = ((0.15, 0.0), (0.06, 0.135))

SIZE = 400
C = SIZE / 2
R = RADIUS * SIZE


def n(v):
    s = f"{v:.2f}".rstrip("0").rstrip(".")
    return "0" if s in ("-0", "") else s


# World to view, row-major: coin3d.js viewMatrix() with the pointer at rest. World: x towards
# the reader, y to the right, z up to |0>. View: x right, y up, z towards the reader.
_ce, _se = math.cos(ELEVATION), math.sin(ELEVATION)
V = [[0, 1, 0], [-_se, 0, _ce], [_ce, 0, _se]]


def apply(v):
    return [sum(V[i][j] * v[j] for j in range(3)) for i in range(3)]


def tip_at(t):
    """coin3d.js tipAt(): the tip of the state vector t ms after the start, in the world frame."""
    th = THETA + NUTATION * math.sin(2 * math.pi * t / NUTATION_MS)
    ph = PHI0 + 2 * math.pi * t / PRECESSION_MS
    return [math.sin(th) * math.cos(ph), math.sin(th) * math.sin(ph), math.cos(th)]


def xy(p):
    """A view point (unit sphere) in SVG user units (y down)."""
    return C + p[0] * R, C - p[1] * R


def pt(p):
    x, y = xy(p)
    return f"{n(x)} {n(y)}"


def smoothstep(a, b, x):
    t = max(0.0, min(1.0, (x - a) / (b - a)))
    return t * t * (3 - 2 * t)


# ------------------------------------------------------------------ circles on the sphere

def circle_part(center, e1, e2, a, b):
    """The arc a..b of the circle center + cos(t) e1 + sin(t) e2 (view space) as SVG path data,
    split where it crosses the silhouette: (the parts facing the reader, the parts behind)."""
    shape = _shape(e1, e2)
    p = lambda t: [center[i] + math.cos(t) * e1[i] + math.sin(t) * e2[i] for i in range(3)]
    A, B, zc = e1[2], e2[2], center[2]
    amp = math.hypot(A, B)
    cuts = [a, b]
    if amp > 1e-9 and abs(zc) < amp:
        mid, half = math.atan2(B, A), math.acos(max(-1.0, min(1.0, -zc / amp)))
        cuts += [c + 2 * math.pi * k for c in (mid - half, mid + half) for k in range(-2, 3) if a < c + 2 * math.pi * k < b]
    cuts.sort()
    near, far = "", ""
    for s, e in zip(cuts, cuts[1:]):
        if e - s < 1e-6:
            continue
        piece = _arcs(p, shape, s, e)
        if p((s + e) / 2)[2] >= 0:
            near += piece
        else:
            far += piece
    return near, far


def _shape(e1, e2):
    """Radii and rotation (SVG) of the ellipse with the conjugate semi-diameters e1.xy and e2.xy."""
    ax, ay, bx, by = e1[0], e1[1], e2[0], e2[1]
    t0 = 0.5 * math.atan2(2 * (ax * bx + ay * by), (ax * ax + ay * ay) - (bx * bx + by * by))
    u = (ax * math.cos(t0) + bx * math.sin(t0), ay * math.cos(t0) + by * math.sin(t0))
    v = (-ax * math.sin(t0) + bx * math.cos(t0), -ay * math.sin(t0) + by * math.cos(t0))
    return math.hypot(*u) * R, math.hypot(*v) * R, math.degrees(math.atan2(-u[1], u[0]))


def circle_halves(center, e1, e2):
    """The circle center + cos(a) e1 + sin(a) e2 (view space) as SVG path data, split where it
    crosses the silhouette: (the part facing the reader, the part behind)."""
    shape = _shape(e1, e2)
    p = lambda a: [center[i] + math.cos(a) * e1[i] + math.sin(a) * e2[i] for i in range(3)]
    # depth along the circle: zc + A cos a + B sin a; the reader sees the part where it is positive
    A, B, zc = e1[2], e2[2], center[2]
    amp = math.hypot(A, B)
    if amp < 1e-9 or abs(zc) >= amp:
        whole = _arcs(p, shape, 0, 2 * math.pi)
        return (whole, "") if zc > 0 else ("", whole)
    mid, half = math.atan2(B, A), math.acos(max(-1.0, min(1.0, -zc / amp)))
    return _arcs(p, shape, mid - half, mid + half), _arcs(p, shape, mid + half, mid - half + 2 * math.pi)


def _arcs(p, shape, a, b):
    """The projection from parameter a to b, as elliptical arcs of less than half a turn each,
    so that the arc flags are never ambiguous."""
    parts = max(1, math.ceil((b - a) / (math.pi * 0.9)))
    out = "M" + pt(p(a))
    for i in range(parts):
        s, e = a + (b - a) * i / parts, a + (b - a) * (i + 1) / parts
        (x1, y1), (x2, y2), (x3, y3) = xy(p(s)), xy(p((s + e) / 2)), xy(p(e))
        sweep = 1 if (x2 - x1) * (y3 - y2) - (y2 - y1) * (x3 - x2) > 0 else 0      # clockwise on screen
        out += f"A{n(shape[0])} {n(shape[1])} {n(shape[2])} 0 {sweep} {n(x3)} {n(y3)}"
    return out


def grid():
    """Latitudes every 30 degrees (the equator apart) and meridians half a step off the middle,
    which stop at 72 degrees so that they do not crowd the poles."""
    near, far, eq = [], [], ("", "")
    for k in range(-2, 3):
        c, s = math.cos(k * STEP), math.sin(k * STEP)
        halves = circle_halves(apply([0, 0, s]), [x * c for x in apply([1, 0, 0])], [x * c for x in apply([0, 1, 0])])
        if k == 0:
            eq = halves
        else:
            near.append(halves[0])
            far.append(halves[1])
    top = math.acos(MERIDIAN_END)
    for j in range(round(2 * math.pi / STEP)):
        lon = (j + 0.5) * STEP
        a, b = circle_part([0, 0, 0], apply([math.cos(lon), math.sin(lon), 0]), apply([0, 0, 1]), -top, top)
        near.append(a)
        far.append(b)
    return "".join(near), "".join(far), eq[0], eq[1]


# ------------------------------------------------------------------ the picture

def gradient(gid, cls, attrs, fn, count=14, power=1.0):
    """A radial gradient whose stop opacities sample fn(s), s = 0..1 along its radius."""
    stops = "".join(f'<stop offset="{n((i / count) ** power)}" stop-opacity="{fn((i / count) ** power):.3f}"/>' for i in range(count + 1))
    return f'<radialGradient id="{gid}" class="{cls}" {attrs} gradientUnits="userSpaceOnUse">{stops}</radialGradient>'


def ket_path(cx, cy, one):
    """|0> or |1> as strokes (the shader's ket()): cap height KET_H, centred on (cx, cy)."""
    k = KET_H * R
    X = lambda gx: n(C + cx * R + (gx - 0.65) * k)
    Y = lambda gy: n(C - cy * R - (gy - 0.5) * k)
    d = f"M{X(0)} {Y(-0.22)}V{Y(1.12)}M{X(1.0)} {Y(1.12)}L{X(1.3)} {Y(0.45)}L{X(1.0)} {Y(-0.22)}"
    if one:
        return d + f"M{X(0.3)} {Y(0.82)}L{X(0.52)} {Y(1.0)}V{Y(0.0)}M{X(0.3)} {Y(0.0)}H{X(0.74)}"
    r = n(0.26 * k)
    return d + f"M{X(0.24)} {Y(0.27)}V{Y(0.73)}A{r} {r} 0 0 1 {X(0.76)} {Y(0.73)}V{Y(0.27)}A{r} {r} 0 0 1 {X(0.24)} {Y(0.27)}"


def side_gradient(gid, direction, fn, reach=1.0):
    """A linear gradient across the sphere along `direction` (view x, y; unit length), its stop
    opacities fn(t) with t = -1 on the far side and 1 on the near side, `reach` radii out."""
    dx, dy = direction
    stops = "".join(f'<stop offset="{n(i / 20)}" stop-opacity="{fn(2 * i / 20 - 1):.3f}"/>' for i in range(21))
    return (f'<linearGradient id="{gid}" class="bl-g-white" x1="{n(C - dx * reach * R)}" y1="{n(C + dy * reach * R)}" '
            f'x2="{n(C + dx * reach * R)}" y2="{n(C - dy * reach * R)}" gradientUnits="userSpaceOnUse">{stops}</linearGradient>')


def svg(mark_paths):
    w = tip_at(0)
    tip, foot = apply(w), apply([w[0], w[1], 0])
    north, south = apply([0, 0, 1]), apply([0, 0, -1])
    trail = [apply(tip_at(-i * TRAIL_STEP_MS)) for i in range(TRAIL)]
    mk = MARK / 56                          # one unit of the mark's grid, in view units
    clear = mk * CLEAR_UNITS
    g_near, g_far, eq_near, eq_far = grid()
    z = lambda s: math.sqrt(max(0.0, 1 - s * s))

    def lattice_fade(s):
        r = s * LATTICE_EDGE
        if r < 1:
            return 0.5 * smoothstep(clear, clear + CLEAR_FADE, r)
        return smoothstep(LATTICE_EDGE, 1.06, r) * smoothstep(1.15, 1.35, LATTICE_EDGE)

    # the lattice as a pattern: rows LATTICE[1][1] apart, each shifted by LATTICE[1][0] = 2/5 of a step, so five rows repeat
    b1, ox, oy = LATTICE[0][0] * R, LATTICE[1][0] * R, LATTICE[1][1] * R
    dots = []
    for row in range(5):
        x0 = (-row * ox) % b1
        for dx in ((0, b1) if x0 < 2 else (0,)):
            for dy in ((0, 5 * oy) if row == 0 else (0,)):
                dots.append(f'<circle cx="{n(x0 + dx)}" cy="{n(row * oy + dy)}" r="1.1"/>')

    near_trail, far_trail = [], []
    for i in range(TRAIL - 1):
        a, b = trail[i], trail[i + 1]
        age = (i + 0.5) / (TRAIL - 1)
        (near_trail if a[2] + b[2] >= 0 else far_trail).append(
            f'<path d="M{pt(a)}L{pt(b)}" stroke-width="{n(2.4 - 1.6 * age)}" stroke-opacity="{n((1 - age) ** 1.3)}"/>')

    hx, hy = HIGHLIGHT
    tx, ty = xy(tip)
    sm = mk * R
    cc = f'cx="{n(C)}" cy="{n(C)}"'
    whole = f'width="{SIZE}" height="{SIZE}"'
    sphere = f'{cc} r="{n(R)}"'
    shadow = 2.2                            # the shadow's gradient reaches 2.2 times its nominal ellipse
    return "".join([
        f'<svg class="bloch" viewBox="0 0 {SIZE} {SIZE}" {whole} aria-hidden="true" focusable="false"><defs>',
        gradient("bl-body", "bl-g-ink", f'{cc} r="{n(R)}"', lambda s: 0.23 + 0.77 * (1 - z(s)) ** 2, power=0.5),
        gradient("bl-rim", "bl-g-ink", f'{cc} r="{n(R)}"', lambda s: (1 - z(s)) ** 3, power=0.4),
        gradient("bl-lift", "bl-g-lift", f'{cc} r="{n(R)}"', lambda s: (1 - z(s)) ** 5, power=0.3),
        side_gradient("bl-arc", HIGHLIGHT, lambda t: smoothstep(0.55, 0.97, t), ARC_R),
        f'<filter id="bl-soft" x="-10%" y="-10%" width="120%" height="120%"><feGaussianBlur stdDeviation="{n(ARC_W * R * 0.42)}"/></filter>',
        gradient("bl-fade", "bl-g-white", f'{cc} r="{n(LATTICE_EDGE * R)}"', lattice_fade, count=40),
        gradient("bl-shade", "bl-g-shade", f'cx="0" cy="0" r="1" gradientTransform="translate({n(C)} {n(C - SHADOW_Y * R)}) '
                 f'scale({n(SHADOW_RX * R * shadow)} {n(SHADOW_RY * R * shadow)})"', lambda s: math.exp(-1.6 * (s * shadow) ** 2), count=12),
        gradient("bl-halo", "bl-g-ink", f'cx="{n(tx)}" cy="{n(ty)}" r="14"', lambda s: 0.22 * math.exp(-(s * 14) ** 2 / 36), count=8),
        gradient("bl-hole", "bl-g-black", f'{cc} r="{n((clear + CLEAR_FADE) * R)}"',
                 lambda s: 1 - smoothstep(clear, clear + CLEAR_FADE, s * (clear + CLEAR_FADE)), count=10),
        side_gradient("bl-side", (-hx, -hy), lambda t: smoothstep(0.2, 0.9, t)),
        f'<mask id="bl-clear" maskUnits="userSpaceOnUse" x="0" y="0" {whole}><rect class="bl-white" {whole}/><circle {cc} r="{n((clear + CLEAR_FADE) * R)}" fill="url(#bl-hole)"/></mask>',
        f'<mask id="bl-fade-m" maskUnits="userSpaceOnUse" x="0" y="0" {whole}><rect {whole} fill="url(#bl-fade)"/></mask>',
        f'<mask id="bl-side-m" maskUnits="userSpaceOnUse" x="0" y="0" {whole}><rect {whole} fill="url(#bl-side)"/></mask>',
        f'<pattern id="bl-dots" class="bl-dots" x="{n(C)}" y="{n(C)}" width="{n(b1)}" height="{n(5 * oy)}" patternUnits="userSpaceOnUse">{"".join(dots)}</pattern>',
        "</defs>",
        f'<ellipse class="bl-shadow" cx="{n(C)}" cy="{n(C - SHADOW_Y * R)}" rx="{n(SHADOW_RX * R * shadow)}" ry="{n(SHADOW_RY * R * shadow)}" fill="url(#bl-shade)"/>',
        f'<rect class="bl-lattice" {whole} fill="url(#bl-dots)" mask="url(#bl-fade-m)"/>',
        f'<circle class="bl-body" {sphere} fill="url(#bl-body)"/>',
        '<g mask="url(#bl-clear)">',
        f'<path class="bl-grid-far" d="{g_far}"/><path class="bl-eq-far" d="{eq_far}"/>',
        "</g>",
        f'<g class="bl-trail bl-trail-far">{"".join(far_trail)}</g>',
        f'<ellipse class="bl-plane" {cc} rx="{n(R)}" ry="{n(R * _se)}"/>',
        '<g mask="url(#bl-clear)">',
        f'<path class="bl-axis" d="M{pt(south)}L{pt(north)}"/>',
        f'<path class="bl-proj" d="M{pt(tip)}L{pt(foot)}M{n(C)} {n(C)}L{pt(foot)}"/>',
        f'<path class="bl-vec" d="M{n(C)} {n(C)}L{pt(tip)}"/>',
        "</g>",
        f'<g class="bl-mark" transform="translate({n(C - 32 * sm)} {n(C - 32 * sm)}) scale({sm:.5f})">'
        + "".join(f'<path d="{d}"/>' for d in mark_paths) + "</g>",
        f'<g class="bl-trail">{"".join(near_trail)}</g>',
        f'<circle class="bl-halo" cx="{n(tx)}" cy="{n(ty)}" r="14" fill="url(#bl-halo)"/>',
        f'<circle class="bl-tip" cx="{n(tx)}" cy="{n(ty)}" r="3.4"/><circle class="bl-core" cx="{n(tx)}" cy="{n(ty)}" r="1.3"/>',
        f'<g mask="url(#bl-clear)"><path class="bl-grid-near" d="{g_near}"/><path class="bl-eq-near" d="{eq_near}"/></g>',
        f'<circle class="bl-rim" {sphere} fill="url(#bl-rim)"/>',
        f'<circle class="bl-spec" {cc} r="{n(ARC_R * R)}" stroke="url(#bl-arc)" stroke-width="{n(ARC_W * R * 1.2)}" filter="url(#bl-soft)"/>',
        f'<circle class="bl-lift" {sphere} fill="url(#bl-lift)" mask="url(#bl-side-m)"/>',
        f'<circle class="bl-outline" {sphere}/>',
        f'<circle class="bl-pole" cx="{n(xy(north)[0])}" cy="{n(xy(north)[1])}" r="2"/>',
        f'<circle class="bl-pole bl-pole-far" cx="{n(xy(south)[0])}" cy="{n(xy(south)[1])}" r="2"/>',
        f'<path class="bl-ket" d="{ket_path(north[0], KET_Y, False)}{ket_path(south[0], -KET_Y, True)}"/>',
        "</svg>",
    ])
