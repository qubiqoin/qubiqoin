"""Contrast check for design/assets/tokens.css.

Reads the token file, resolves var() references for the light and the dark
theme, composites translucent colours over the background they are really
drawn on, and measures the WCAG 2.x contrast ratio of every pairing declared
in PAIRINGS below.

Thresholds
  text      4.5 : 1   normal-size text (WCAG 1.4.3)
  large     3.0 : 1   text of 24 px and up, or 18.66 px bold and up (WCAG 1.4.3)
  ui        3.0 : 1   control boundaries, focus indicators, graphics (WCAG 1.4.11)
  disabled  3.0 : 1   QUBIQOIN rule; WCAG exempts disabled controls, we do not
  info      none      decorative hairlines, reported for the record only

The script also fails when the dark theme forgets to define a token that the
light theme defines, because such a token would silently keep its light value.

Usage
  python tools/design/contrast_check.py              table, exit 1 on any failure
  python tools/design/contrast_check.py --markdown   the same rows as a Markdown table
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
TOKENS = REPO / "design" / "assets" / "tokens.css"

THRESHOLDS = {"text": 4.5, "large": 3.0, "ui": 3.0, "disabled": 3.0, "info": None}

# Each pairing: (what it is, foreground layers, background layers, kind).
# Layers are listed from the top down; the last background layer must be opaque.
# A foreground with several layers is itself composited first (for example a
# button border drawn over the button fill).
PAGE = ["--bg-app"]
CARD = ["--bg-card"]
POP = ["--bg-pop"]
INSET_IN_CARD = ["--bg-inset", "--bg-card"]
INSET_ON_PAGE = ["--bg-inset", "--bg-app"]
RAISED_IN_CARD = ["--bg-raised", "--bg-card"]
RAISED_IN_POP = ["--bg-raised", "--bg-pop"]
HOVER_IN_CARD = ["--bg-hover", "--bg-card"]

PAIRINGS: list[tuple[str, list[str], list[str], str]] = [
    # ---- body text
    ("Body text on page", ["--text-primary"], PAGE, "text"),
    ("Body text on surface", ["--text-primary"], CARD, "text"),
    ("Body text on elevated surface", ["--text-primary"], POP, "text"),
    ("Body text on inset (in a card)", ["--text-primary"], INSET_IN_CARD, "text"),
    ("Body text on raised (in a card)", ["--text-primary"], RAISED_IN_CARD, "text"),
    ("Body text on field", ["--text-primary"], ["--bg-field"], "text"),
    ("Body text on code surface", ["--text-primary"], ["--bg-code"], "text"),
    # ---- secondary text
    ("Secondary text on page", ["--text-secondary"], PAGE, "text"),
    ("Secondary text on surface", ["--text-secondary"], CARD, "text"),
    ("Secondary text on elevated surface", ["--text-secondary"], POP, "text"),
    ("Secondary text on inset (in a card)", ["--text-secondary"], INSET_IN_CARD, "text"),
    ("Secondary text on inset (on the page)", ["--text-secondary"], INSET_ON_PAGE, "text"),
    ("Secondary text on raised (in a card)", ["--text-secondary"], RAISED_IN_CARD, "text"),
    ("Secondary text on hover row (in a card)", ["--text-secondary"], HOVER_IN_CARD, "text"),
    ("Secondary text on code surface", ["--text-secondary"], ["--bg-code"], "text"),
    # ---- muted text that carries meaning (labels, captions, placeholders, axis labels)
    ("Muted text on page", ["--text-tertiary"], PAGE, "text"),
    ("Muted text on surface", ["--text-tertiary"], CARD, "text"),
    ("Muted text on elevated surface", ["--text-tertiary"], POP, "text"),
    ("Muted text on inset (in a card)", ["--text-tertiary"], INSET_IN_CARD, "text"),
    ("Muted text on inset (on the page)", ["--text-tertiary"], INSET_ON_PAGE, "text"),
    ("Muted text on raised (in elevated)", ["--text-tertiary"], RAISED_IN_POP, "text"),
    ("Placeholder on field", ["--text-tertiary"], ["--bg-field"], "text"),
    ("Muted text on code surface", ["--text-tertiary"], ["--bg-code"], "text"),
    # ---- display headline, far end of the ink gradient
    ("Headline gradient end on page", ["--ink-2"], PAGE, "large"),
    # ---- buttons
    ("Primary button text, default", ["--btn-primary-text"], ["--btn-primary-bg"], "text"),
    ("Primary button text, hover", ["--btn-primary-text"], ["--btn-primary-bg-hover"], "text"),
    ("Primary button text, active", ["--btn-primary-text"], ["--btn-primary-bg-active"], "text"),
    ("Secondary button text", ["--text-primary"], ["--btn-fill"], "text"),
    ("Secondary button text, hover", ["--text-primary"], ["--btn-fill-hover"], "text"),
    ("Solid tag text", ["--bg-solid"], ["--text-primary"], "text"),
    ("Danger button text", ["--danger-text"], ["--danger-bg"], "text"),
    ("Danger button text, hover", ["--danger-text"], ["--danger-bg-hover"], "text"),
    ("Primary button edge on page, default", ["--btn-primary-line", "--btn-primary-bg"], PAGE, "ui"),
    ("Primary button edge on surface, default", ["--btn-primary-line", "--btn-primary-bg"], CARD, "ui"),
    ("Primary button edge on elevated, default", ["--btn-primary-line", "--btn-primary-bg"], POP, "ui"),
    ("Primary button edge on surface, hover", ["--btn-primary-line", "--btn-primary-bg-hover"], CARD, "ui"),
    ("Primary button edge on elevated, hover", ["--btn-primary-line", "--btn-primary-bg-hover"], POP, "ui"),
    ("Primary button edge on surface, active", ["--btn-primary-line", "--btn-primary-bg-active"], CARD, "ui"),
    ("Primary button edge on elevated, active", ["--btn-primary-line", "--btn-primary-bg-active"], POP, "ui"),
    # ---- links and accent
    ("Link on page", ["--link"], PAGE, "text"),
    ("Link on surface", ["--link"], CARD, "text"),
    ("Link on elevated surface", ["--link"], POP, "text"),
    ("Link on inset (in a card)", ["--link"], INSET_IN_CARD, "text"),
    ("Link on code surface", ["--link"], ["--bg-code"], "text"),
    ("Link hover on page", ["--link-hover"], PAGE, "text"),
    ("Link hover on surface", ["--link-hover"], CARD, "text"),
    ("Accent text on page", ["--accent-text"], PAGE, "text"),
    ("Accent text on surface", ["--accent-text"], CARD, "text"),
    ("Accent text on elevated surface", ["--accent-text"], POP, "text"),
    ("Accent text on its tint (in a card)", ["--accent-text"], ["--accent-soft", "--bg-card"], "text"),
    ("Accent text on its tint (on the page)", ["--accent-text"], ["--accent-soft", "--bg-app"], "text"),
    ("Accent text on its tint (elevated)", ["--accent-text"], ["--accent-soft", "--bg-pop"], "text"),
    ("Accent indicator on surface", ["--accent"], CARD, "ui"),
    ("Accent indicator on page", ["--accent"], PAGE, "ui"),
    ("Accent indicator on its tint (in a card)", ["--accent"], ["--accent-soft", "--bg-card"], "ui"),
    # ---- status
    ("Success text on its tint (in a card)", ["--status-success"], ["--status-success-bg", "--bg-card"], "text"),
    ("Success text on its tint (on the page)", ["--status-success"], ["--status-success-bg", "--bg-app"], "text"),
    ("Success text on its tint (elevated)", ["--status-success"], ["--status-success-bg", "--bg-pop"], "text"),
    ("Success text on surface", ["--status-success"], CARD, "text"),
    ("Success text on page", ["--status-success"], PAGE, "text"),
    ("Warning text on its tint (in a card)", ["--status-warning"], ["--status-warning-bg", "--bg-card"], "text"),
    ("Warning text on its tint (on the page)", ["--status-warning"], ["--status-warning-bg", "--bg-app"], "text"),
    ("Warning text on its tint (elevated)", ["--status-warning"], ["--status-warning-bg", "--bg-pop"], "text"),
    ("Warning text on surface", ["--status-warning"], CARD, "text"),
    ("Warning text on page", ["--status-warning"], PAGE, "text"),
    ("Error text on its tint (in a card)", ["--status-error"], ["--status-error-bg", "--bg-card"], "text"),
    ("Error text on its tint (on the page)", ["--status-error"], ["--status-error-bg", "--bg-app"], "text"),
    ("Error text on its tint (elevated)", ["--status-error"], ["--status-error-bg", "--bg-pop"], "text"),
    ("Error text on surface", ["--status-error"], CARD, "text"),
    ("Error text on page", ["--status-error"], PAGE, "text"),
    ("Body text on success tint (notice)", ["--text-primary"], ["--status-success-bg", "--bg-card"], "text"),
    ("Body text on warning tint (notice)", ["--text-primary"], ["--status-warning-bg", "--bg-card"], "text"),
    ("Body text on error tint (notice)", ["--text-primary"], ["--status-error-bg", "--bg-card"], "text"),
    ("Success text on code surface (copied)", ["--status-success"], ["--bg-code"], "text"),
    ("Invalid field border against field", ["--status-error"], ["--bg-field"], "ui"),
    # ---- focus
    ("Focus ring against page", ["--focus-color"], PAGE, "ui"),
    ("Focus ring against surface", ["--focus-color"], CARD, "ui"),
    ("Focus ring against elevated surface", ["--focus-color"], POP, "ui"),
    ("Focus ring against field", ["--focus-color"], ["--bg-field"], "ui"),
    ("Focus gap against primary button", ["--focus-gap"], ["--btn-primary-bg"], "ui"),
    ("Focus ring against its gap", ["--focus-color"], ["--focus-gap"], "ui"),
    # ---- borders of controls
    ("Strong border against surface", ["--line-strong"], CARD, "ui"),
    ("Strong border against page", ["--line-strong"], PAGE, "ui"),
    ("Strong border against elevated surface", ["--line-strong"], POP, "ui"),
    ("Strong border against field", ["--line-strong"], ["--bg-field"], "ui"),
    # ---- disabled (QUBIQOIN rule)
    ("Disabled text on disabled fill", ["--text-disabled"], ["--bg-disabled"], "disabled"),
    # ---- chart series on a card
    ("Chart series 1 on surface", ["--chart-1"], CARD, "ui"),
    ("Chart series 2 on surface", ["--chart-2"], CARD, "ui"),
    ("Chart series 3 on surface", ["--chart-3"], CARD, "ui"),
    ("Chart series 4 on surface", ["--chart-4"], CARD, "ui"),
    ("Chart series 5 on surface", ["--chart-5"], CARD, "ui"),
    # ---- decorative, for the record
    ("Hairline against surface (decorative)", ["--line"], CARD, "info"),
    ("Hairline against page (decorative)", ["--line"], PAGE, "info"),
    ("Middle line against surface (decorative)", ["--line-mid"], CARD, "info"),
    ("Success border against surface (decorative)", ["--status-success-line"], CARD, "info"),
    ("Warning border against surface (decorative)", ["--status-warning-line"], CARD, "info"),
    ("Error border against surface (decorative)", ["--status-error-line"], CARD, "info"),
]

RGBA = tuple[float, float, float, float]


# ------------------------------------------------------------------ css parsing
def strip_comments(css: str) -> str:
    return re.sub(r"/\*.*?\*/", "", css, flags=re.S)


def top_level_rules(css: str) -> list[tuple[str, str]]:
    """Split CSS into (prelude, body) for every top-level block."""
    rules = []
    depth = 0
    start = 0
    prelude = ""
    body_start = 0
    for i, ch in enumerate(css):
        if ch == "{":
            if depth == 0:
                prelude = css[start:i].strip()
                body_start = i + 1
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth < 0:
                raise SystemExit("tokens.css: unbalanced braces")
            if depth == 0:
                rules.append((prelude, css[body_start:i]))
                start = i + 1
    if depth != 0:
        raise SystemExit("tokens.css: unbalanced braces")
    return rules


def declarations(body: str) -> dict[str, str]:
    out: dict[str, str] = {}
    depth = 0
    current = ""
    for ch in body:
        if ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
        if ch == ";" and depth == 0:
            _add_declaration(out, current)
            current = ""
        else:
            current += ch
    _add_declaration(out, current)
    return out


def _add_declaration(out: dict[str, str], text: str) -> None:
    if ":" not in text:
        return
    name, value = text.split(":", 1)
    name = name.strip()
    if name.startswith("--"):
        out[name] = " ".join(value.split())


def load_themes(path: Path) -> tuple[dict[str, dict[str, str]], list[str]]:
    """Return ({'light': tokens, 'dark': tokens}, problems)."""
    css = strip_comments(path.read_text(encoding="utf-8"))
    root: dict[str, str] = {}          # every block that matches :root (applies to both themes)
    light_only: dict[str, str] = {}    # [data-theme="light"] without :root
    dark: dict[str, str] = {}
    light_theme_block: dict[str, str] = {}  # the block that carries the light theme's colours
    problems: list[str] = []
    for prelude, body in top_level_rules(css):
        if prelude.startswith("@"):
            if prelude.startswith("@media") and re.search(r"--[\w-]+\s*:\s*[^;]*(#|rgb)", body):
                problems.append(f"colour token declared inside {prelude!r}: the checker does not follow media queries")
            continue
        selectors = [s.strip() for s in prelude.split(",")]
        decl = declarations(body)
        is_root = ":root" in selectors
        is_light = '[data-theme="light"]' in selectors
        is_dark = '[data-theme="dark"]' in selectors
        if is_root:
            root.update(decl)
        if is_light and not is_root:
            light_only.update(decl)
        if is_light:
            light_theme_block.update(decl)
        if is_dark:
            dark.update(decl)
    if not light_theme_block:
        problems.append('no rule with the selector [data-theme="light"] found')
    if not dark:
        problems.append('no rule with the selector [data-theme="dark"] found')
    for name in light_theme_block:
        if name not in dark:
            problems.append(f"{name} is defined for the light theme but not for the dark theme")
    for name in dark:
        if name not in light_theme_block:
            problems.append(f"{name} is defined for the dark theme but not for the light theme")
    light = dict(root)
    light.update(light_only)
    dark_full = dict(root)
    dark_full.update(dark)
    return {"light": light, "dark": dark_full}, problems


# ------------------------------------------------------------- value resolution
_VAR = re.compile(r"var\(\s*(--[\w-]+)\s*(?:,\s*((?:[^()]|\([^()]*\))*))?\)")


def resolve(tokens: dict[str, str], name: str, depth: int = 0) -> str:
    if depth > 24:
        raise ValueError(f"{name}: var() references are circular")
    if name not in tokens:
        raise ValueError(f"{name} is not defined")
    value = tokens[name]

    def sub(match: re.Match) -> str:
        ref, fallback = match.group(1), match.group(2)
        if ref in tokens:
            return resolve(tokens, ref, depth + 1)
        if fallback is not None:
            return fallback.strip()
        raise ValueError(f"{name} refers to {ref}, which is not defined")

    previous = None
    while previous != value and "var(" in value:
        previous = value
        value = _VAR.sub(sub, value)
    return value.strip()


def _channel(text: str) -> float:
    text = text.strip()
    if text.endswith("%"):
        return float(text[:-1]) * 255.0 / 100.0
    return float(text)


def _alpha(text: str) -> float:
    text = text.strip()
    if text.endswith("%"):
        return float(text[:-1]) / 100.0
    return float(text)


def parse_color(value: str) -> RGBA:
    v = value.strip().lower()
    if v == "transparent":
        return (0.0, 0.0, 0.0, 0.0)
    if v == "white":
        return (255.0, 255.0, 255.0, 1.0)
    if v == "black":
        return (0.0, 0.0, 0.0, 1.0)
    m = re.fullmatch(r"#([0-9a-f]{3,8})", v)
    if m:
        h = m.group(1)
        if len(h) in (3, 4):
            h = "".join(c * 2 for c in h)
        if len(h) not in (6, 8):
            raise ValueError(f"bad hex colour {value!r}")
        r, g, b = (int(h[i:i + 2], 16) for i in (0, 2, 4))
        a = int(h[6:8], 16) / 255.0 if len(h) == 8 else 1.0
        return (float(r), float(g), float(b), a)
    m = re.fullmatch(r"rgba?\(([^)]*)\)", v)
    if m:
        inner = m.group(1)
        alpha = 1.0
        if "/" in inner:
            inner, a = inner.split("/", 1)
            alpha = _alpha(a)
        parts = [p for p in re.split(r"[,\s]+", inner.strip()) if p]
        if len(parts) == 4:
            alpha = _alpha(parts[3])
            parts = parts[:3]
        if len(parts) != 3:
            raise ValueError(f"bad rgb colour {value!r}")
        r, g, b = (_channel(p) for p in parts)
        return (r, g, b, alpha)
    raise ValueError(f"not a single colour: {value!r}")


def over(top: RGBA, bottom: RGBA) -> RGBA:
    """Source-over compositing of two straight-alpha colours."""
    ta, ba = top[3], bottom[3]
    a = ta + ba * (1 - ta)
    if a == 0:
        return (0.0, 0.0, 0.0, 0.0)
    return tuple((top[i] * ta + bottom[i] * ba * (1 - ta)) / a for i in range(3)) + (a,)  # type: ignore[return-value]


def flatten(tokens: dict[str, str], layers: list[str]) -> RGBA:
    """Composite named layers, listed from the top down."""
    result: RGBA = (0.0, 0.0, 0.0, 0.0)
    for name in reversed(layers):
        result = over(parse_color(resolve(tokens, name)), result)
    return result


def luminance(c: RGBA) -> float:
    def lin(v: float) -> float:
        s = v / 255.0
        return s / 12.92 if s <= 0.03928 else ((s + 0.055) / 1.055) ** 2.4

    return 0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])


def contrast(fg: RGBA, bg: RGBA) -> float:
    l1, l2 = luminance(fg), luminance(bg)
    hi, lo = max(l1, l2), min(l1, l2)
    return (hi + 0.05) / (lo + 0.05)


def to_hex(c: RGBA) -> str:
    return "#%02x%02x%02x" % tuple(int(round(max(0.0, min(255.0, v)))) for v in c[:3])


# ---------------------------------------------------------------------- report
def evaluate(themes: dict[str, dict[str, str]]):
    rows = []
    for theme in ("light", "dark"):
        tokens = themes[theme]
        for label, fg_layers, bg_layers, kind in PAIRINGS:
            try:
                bg = flatten(tokens, bg_layers)
                if bg[3] < 0.999:
                    raise ValueError("background stack is not opaque")
                fg = over(flatten(tokens, fg_layers), bg)
                ratio = contrast(fg, bg)
                need = THRESHOLDS[kind]
                ok = True if need is None else ratio + 1e-9 >= need
                rows.append((theme, label, " over ".join(fg_layers), to_hex(fg), " over ".join(bg_layers),
                             to_hex(bg), ratio, kind, need, ok, ""))
            except ValueError as exc:
                rows.append((theme, label, " over ".join(fg_layers), "?", " over ".join(bg_layers), "?",
                             0.0, kind, THRESHOLDS[kind], False, str(exc)))
    return rows


def print_table(rows) -> None:
    head = ("theme", "pairing", "foreground", "fg", "background", "bg", "ratio", "kind", "min", "result")
    table = [head]
    for theme, label, fg_name, fg_hex, bg_name, bg_hex, ratio, kind, need, ok, err in rows:
        result = "ERROR " + err if err else ("info" if need is None else ("PASS" if ok else "FAIL"))
        table.append((theme, label, fg_name, fg_hex, bg_name, bg_hex, f"{ratio:5.2f}", kind,
                      "-" if need is None else f"{need:.1f}", result))
    widths = [max(len(str(r[i])) for r in table) for i in range(len(head))]
    for n, r in enumerate(table):
        print("  ".join(str(c).ljust(widths[i]) for i, c in enumerate(r)).rstrip())
        if n == 0:
            print("  ".join("-" * w for w in widths))


def print_markdown(rows) -> None:
    for theme in ("light", "dark"):
        print(f"### {theme.capitalize()} theme\n")
        print("| Pairing | Foreground | Background | Ratio | Minimum | Result |")
        print("|---|---|---|---:|---:|---|")
        for t, label, fg_name, fg_hex, bg_name, bg_hex, ratio, kind, need, ok, err in rows:
            if t != theme:
                continue
            result = "error" if err else ("info" if need is None else ("pass" if ok else "FAIL"))
            minimum = "-" if need is None else f"{need:.1f}"
            print(f"| {label} | `{fg_name}` `{fg_hex}` | `{bg_name}` `{bg_hex}` | {ratio:.2f} | {minimum} | {result} |")
        print()


def main(argv: list[str]) -> int:
    themes, problems = load_themes(TOKENS)
    rows = evaluate(themes)
    if "--markdown" in argv:
        print_markdown(rows)
    else:
        print_table(rows)
    failures = [r for r in rows if not r[9]]
    enforced = [r for r in rows if r[8] is not None]
    print()
    for p in problems:
        print("PROBLEM:", p)
    print(f"{len(enforced)} enforced pairings in 2 themes, {len(failures)} failed, {len(problems)} token problems.")
    return 1 if failures or problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
