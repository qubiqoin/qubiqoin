# Design system

QUBIQOIN (ticker QBQ, QUBIQOIN Network, base unit: qubit) has one visual system for the
desktop wallet and both websites. This document describes it, records the measured contrast
of every colour pairing that carries meaning, and says how each file is regenerated.

* “Post-quantum money. Built on qubits.”
* Supporting line: "Transparent digital cash for the quantum age."

## Files

| Path | What it is |
|---|---|
| `design/assets/tokens.css` | The single token file: fonts, colours for both themes, type scale, space, radii, control heights, numerals. |
| `design/assets/theme-init.js` | Sets `data-theme` and `data-fx` on `<html>` before first paint; exposes `window.qbqToggleTheme()`. |
| `design/assets/fx.css`, `fx.js` | Base styles, surfaces, controls, status, charts, search panel, page background, reveal, cursor light. |
| `design/assets/loader/` | The loader: `qbq-loader.css`, `qbq-loader.js`, `loader.html` (markup to paste). |
| `design/assets/brand/` | The logo as SVG; `brand/png/` holds the generated PNG copies. |
| `design/assets/icons/` | Generated favicons, app icons, the Windows `.ico`, social cards and README banners. |
| `design/assets/fonts/` | Space Grotesk, Inter, JetBrains Mono (WOFF2) with their licence texts. |
| `design/assets/noise.png` | Generated 128 px grain tile used by the page background. |
| `design/preview/` | A local preview page and its screenshots (`screens/`). |
| `design/dist/` | Build output (the brand kit zip). Not tracked. |
| `tools/design/` | The scripts that build and check all of the above. |

The CSS and JavaScript make no network request, contain no inline event handler and run
under `Content-Security-Policy: script-src 'self'; style-src 'self'`. The preview page sets
exactly that policy, so a violation would show up there first.

## Principles

The structure is inherited from the upstream design, where it is called Obsidian. In our
words:

1. **Solid surfaces.** Text always sits on an opaque layer: the page, a card one step above
   it, and an elevated layer for menus and dialogs. Nothing readable is placed on blur or on
   a moving background.
2. **Hairlines, not boxes.** Layers are separated by 1 px lines. A decorative hairline may be
   faint; the border of a control may not, so there is a separate strong line that measures
   at least 3:1.
3. **Deliberate spacing.** A 4 px base, one control height, five radii. Things line up
   because they share the same few numbers.
4. **Strong type, large figures.** Headlines are tight and heavy; money is shown large, in
   tabular numerals, so digits stay in their columns.
5. **Restraint.** One accent colour. Effects are quiet and optional: a faint jade mesh, a
   grid, a little grain, a soft light under the cursor on capable devices.
6. **Fast on weak devices.** Only opacity and transform are animated. Blur is limited to
   layers over moving content and is switched off, with every animation, on weak devices and
   for people who ask for reduced motion.
7. **Colour is never the only signal.** Green, amber and red always come with a word or an
   icon.

## Themes

Light is the default theme for everyone. Dark is available through a toggle.

* `:root` and `[data-theme="light"]` define the light theme; `[data-theme="dark"]` defines
  dark. A `data-theme` attribute on any element re-themes its subtree, which the preview uses
  to show the logo on both backgrounds at once.
* `theme-init.js` runs synchronously in `<head>`. It reads `localStorage["qbq-theme"]`
  (`light` or `dark`); anything else, including nothing, gives light. **The operating system
  preference is not followed.** `window.qbqToggleTheme()` flips and stores the choice,
  `window.qbqSetTheme(name)` sets it, `window.qbqGetTheme()` reads it, and a `qbq-theme`
  event is dispatched on `window` after every change. A change made in another tab is
  followed through the `storage` event.
* The same script sets `data-fx`: `low` on weak devices (2 cores or fewer, 2 GB or less,
  Save-Data, reduced transparency), `high` otherwise; `localStorage["qbq-fx"]` overrides it.
* Any button with the attribute `data-qbq-theme-toggle` toggles the theme (handled by
  `fx.js`, which also keeps `aria-pressed` in step).

```html
<link rel="stylesheet" href="assets/tokens.css">
<link rel="stylesheet" href="assets/fx.css">
<script src="assets/theme-init.js"></script>
<script src="assets/fx.js" defer></script>
```

## Palette

The logo uses mint and ice on ink, or teal and jade on frost. See [Logo](#logo)
for the precise values. The tables below document the underlying tokens in
`design/assets/tokens.css`. Individual products can override these tokens in the
wallet and website stylesheets.

| Name | Value | Use |
|---|---|---|
| Base teal | `#006d60` | Primary buttons (white text, both themes), focus and accent on light |
| Teal, deep | `#005c51` | Primary hover; links and accent text on light |
| Teal, deeper | `#00483e` | Primary pressed; link hover on light |
| Mint | `#5ce8d6` | Accent, links and focus on dark |
| Ink | `#0b211d` | Text on light; elevated surface on dark |
| White | `#ffffff` | Surface on light; text on dark |
| Black | `#000000` | Page on dark |

The base action colour `#006d60` has a contrast ratio of 6.26:1 with white text.
The hover and pressed states use progressively darker shades.

### Token values

| Token | Light | Dark |
|---|---|---|
| `--bg-app` (page) | `#f8fbfa` | `#000000` |
| `--bg-card` (surface) | `#ffffff` | `#081410` |
| `--bg-card-2` | `#ffffff` | `#0d1a17` |
| `--bg-pop` (elevated surface) | `#ffffff` | `#0b211d` |
| `--bg-inset` | `rgba(11, 33, 29, .035)` | `rgba(123, 221, 203, .045)` |
| `--bg-raised` | `rgba(11, 33, 29, .06)` | `rgba(123, 221, 203, .09)` |
| `--bg-hover` | `rgba(11, 33, 29, .05)` | `rgba(123, 221, 203, .07)` |
| `--bg-field` | `#ffffff` | `#030b09` |
| `--bg-code` (code and mono surface) | `#f1f5f4` | `#061714` |
| `--bg-disabled` | `#ecf0ef` | `#151f1c` |
| `--bg-float` | `rgba(255, 255, 255, .88)` | `rgba(8, 20, 16, .84)` |
| `--bg-float-low` | `#ffffff` | `#0d1a17` |
| `--bg-solid` | `#f8fbfa` | `#081410` |
| `--text-primary` | `#0b211d` | `#ffffff` |
| `--text-secondary` | `#354e46` | `#b0c6bf` |
| `--text-tertiary` (muted) | `#4e645e` | `#91a9a1` |
| `--text-disabled` | `#6f837e` | `#697b76` |
| `--ink-2` (far end of the headline gradient) | `#3e514b` | `#abd3c5` |
| `--line` (hairline, decorative) | `rgba(11, 33, 29, .10)` | `rgba(123, 221, 203, .10)` |
| `--line-mid` (dialogs, selected segment) | `rgba(11, 33, 29, .20)` | `rgba(123, 221, 203, .20)` |
| `--line-strong` (border of controls) | `#70847e` | `#5a746d` |
| `--line-solid` | `#e7eceb` | `#192622` |
| `--line-disabled` | `#dae1df` | `#273934` |
| `--btn-primary-bg` | `#006d60` | `#006d60` |
| `--btn-primary-bg-hover` | `#005c51` | `#005c51` |
| `--btn-primary-bg-active` | `#00483e` | `#00483e` |
| `--btn-primary-text` | `#ffffff` | `#ffffff` |
| `--btn-primary-line` | `transparent` | `#39bba4` |
| `--btn-fill` (secondary button) | `#ffffff` | `#0b211d` |
| `--btn-fill-hover` | `#f3f7f6` | `#1b2925` |
| `--danger-bg` / `--danger-bg-hover` / `--danger-text` | `#b91c1c` / `#991b1b` / `#ffffff` | `#b91c1c` / `#991b1b` / `#ffffff` |
| `--accent` | `#006d60` | `#5ce8d6` |
| `--accent-text` | `#005c51` | `#5ce8d6` |
| `--accent-soft` | `rgba(0, 109, 96, .09)` | `rgba(92, 232, 214, .13)` |
| `--accent-line` | `rgba(0, 109, 96, .38)` | `rgba(92, 232, 214, .42)` |
| `--link` / `--link-hover` | `#005c51` / `#00483e` | `#5ce8d6` / `#b4f0df` |
| `--focus-color` / `--focus-gap` | `#006d60` / `#ffffff` | `#5ce8d6` / `#000000` |
| `--status-success` / `-bg` / `-line` | `#047857` / `#e7f7ef` / `#9ad9bd` | `#34d399` / `rgba(52, 211, 153, .12)` / `#164e3b` |
| `--status-warning` / `-bg` / `-line` | `#92400e` / `#fff4d6` / `#efcb74` | `#fbbf24` / `rgba(251, 191, 36, .12)` / `#5a4512` |
| `--status-error` / `-bg` / `-line` | `#b91c1c` / `#fdecec` / `#f0b1b1` | `#f87171` / `rgba(248, 113, 113, .13)` / `#6b2530` |
| `--chart-1` to `--chart-5` | `#006d60` `#468223` `#13493f` `#59736b` `#b45309` | `#53e7ce` `#adcd62` `#c0f7ea` `#91a9a1` `#fbbf24` |
| `--chart-grid` / `--chart-fill` | `rgba(11, 33, 29, .10)` / `rgba(0, 109, 96, .16)` | `rgba(123, 221, 203, .12)` / `rgba(83, 231, 206, .2)` |
| `--scrim` (overlay behind dialogs) | `rgba(11, 33, 29, .48)` | `rgba(0, 0, 0, .68)` |
| `--shadow-card` | `0 1px 2px rgba(11, 33, 29, .05), 0 14px 30px -22px rgba(11, 33, 29, .22)` | `0 1px 0 rgba(0, 0, 0, .5), 0 22px 44px -30px rgba(0, 0, 0, .9)` |
| `--shadow-pop` | `0 0 0 1px rgba(11, 33, 29, .06), 0 24px 60px -14px rgba(11, 33, 29, .28), 0 8px 20px -8px rgba(11, 33, 29, .14)` | `0 0 0 1px rgba(123, 221, 203, .08), 0 24px 70px -12px rgba(0, 0, 0, .85), 0 8px 24px -8px rgba(0, 0, 0, .7)` |

The focus ring is `--focus-ring`: 2 px of `--focus-gap`, then 2 px of `--focus-color`.

Use `--text-tertiary` for muted text and `--accent-text` for text on an accent tint.
Use `--accent` for the marks and indicators in that tint.

### Measured contrast

Measured by `tools/design/contrast_check.py` from the token file: `var()` references are
resolved, and translucent colours are composited over the background they are really drawn
on (an inset over a card, a tint over the page, a border over its button). Thresholds:
4.5:1 for normal text, 3:1 for large text and for non-text parts of the interface (borders
of controls, the focus ring, chart series). Disabled controls are exempt in WCAG; here they
must still reach 3:1. The script declares 91 enforced pairings per theme (182 in total) and
6 decorative ones that are reported without a threshold; it exits non-zero on any failure
and when the dark theme leaves out a token the light theme defines. Current result: 182
enforced, 0 failed, exit status 0.

| Pairing | Light | Ratio | Dark | Ratio | Min |
|---|---|---:|---|---:|---:|
| Body text on page | `#0b211d` on `#f8fbfa` | 16.14 | `#ffffff` on `#000000` | 21.00 | 4.5 |
| Body text on surface | `#0b211d` on `#ffffff` | 16.81 | `#ffffff` on `#081410` | 18.79 | 4.5 |
| Body text on elevated surface | `#0b211d` on `#ffffff` | 16.81 | `#ffffff` on `#0b211d` | 16.81 | 4.5 |
| Body text on code surface | `#0b211d` on `#f1f5f4` | 15.29 | `#ffffff` on `#061714` | 18.41 | 4.5 |
| Secondary text on page | `#354e46` on `#f8fbfa` | 8.66 | `#b0c6bf` on `#000000` | 11.68 | 4.5 |
| Secondary text on surface | `#354e46` on `#ffffff` | 9.01 | `#b0c6bf` on `#081410` | 10.44 | 4.5 |
| Secondary text on inset (on the page) | `#354e46` on `#f0f3f2` | 8.09 | `#b0c6bf` on `#060a09` | 11.07 | 4.5 |
| Secondary text on raised (in a card) | `#354e46` on `#f0f2f1` | 8.01 | `#b0c6bf` on `#122621` | 8.80 | 4.5 |
| Muted text on page | `#4e645e` on `#f8fbfa` | 6.10 | `#91a9a1` on `#000000` | 8.39 | 4.5 |
| Muted text on surface | `#4e645e` on `#ffffff` | 6.35 | `#91a9a1` on `#081410` | 7.51 | 4.5 |
| Muted text on elevated surface | `#4e645e` on `#ffffff` | 6.35 | `#91a9a1` on `#0b211d` | 6.72 | 4.5 |
| Muted text on inset (on the page) | `#4e645e` on `#f0f3f2` | 5.70 | `#91a9a1` on `#060a09` | 7.96 | 4.5 |
| Muted text on raised (in elevated) | `#4e645e` on `#f0f2f1` | 5.64 | `#91a9a1` on `#15322d` | 5.51 | 4.5 |
| Placeholder on field | `#4e645e` on `#ffffff` | 6.35 | `#91a9a1` on `#030b09` | 7.95 | 4.5 |
| Headline gradient end on page | `#3e514b` on `#f8fbfa` | 8.12 | `#abd3c5` on `#000000` | 12.86 | 3.0 |
| Primary button text, default | `#ffffff` on `#006d60` | 6.26 | `#ffffff` on `#006d60` | 6.26 | 4.5 |
| Primary button text, hover | `#ffffff` on `#005c51` | 7.93 | `#ffffff` on `#005c51` | 7.93 | 4.5 |
| Primary button text, active | `#ffffff` on `#00483e` | 10.52 | `#ffffff` on `#00483e` | 10.52 | 4.5 |
| Primary button edge on surface, default | `#006d60` on `#ffffff` | 6.26 | `#39bba4` on `#081410` | 7.89 | 3.0 |
| Primary button edge on elevated, active | `#00483e` on `#ffffff` | 10.52 | `#39bba4` on `#0b211d` | 7.06 | 3.0 |
| Secondary button text | `#0b211d` on `#ffffff` | 16.81 | `#ffffff` on `#0b211d` | 16.81 | 4.5 |
| Danger button text | `#ffffff` on `#b91c1c` | 6.47 | `#ffffff` on `#b91c1c` | 6.47 | 4.5 |
| Link on page | `#005c51` on `#f8fbfa` | 7.61 | `#5ce8d6` on `#000000` | 13.97 | 4.5 |
| Link on surface | `#005c51` on `#ffffff` | 7.93 | `#5ce8d6` on `#081410` | 12.50 | 4.5 |
| Link on code surface | `#005c51` on `#f1f5f4` | 7.21 | `#5ce8d6` on `#061714` | 12.25 | 4.5 |
| Accent text on its tint (on the page) | `#005c51` on `#e2eeec` | 6.68 | `#5ce8d6` on `#0c1e1c` | 11.45 | 4.5 |
| Accent indicator on its tint (in a card) | `#006d60` on `#e8f2f1` | 5.48 | `#5ce8d6` on `#13302a` | 9.46 | 3.0 |
| Success text on its tint (in a card) | `#047857` on `#e7f7ef` | 4.95 | `#34d399` on `#0d2b20` | 7.90 | 4.5 |
| Success text on surface | `#047857` on `#ffffff` | 5.48 | `#34d399` on `#081410` | 9.77 | 4.5 |
| Warning text on its tint (in a card) | `#92400e` on `#fff4d6` | 6.47 | `#fbbf24` on `#252912` | 8.99 | 4.5 |
| Warning text on surface | `#92400e` on `#ffffff` | 7.09 | `#fbbf24` on `#081410` | 11.25 | 4.5 |
| Error text on its tint (in a card) | `#b91c1c` on `#fdecec` | 5.66 | `#f87171` on `#27201d` | 5.79 | 4.5 |
| Error text on its tint (elevated) | `#b91c1c` on `#fdecec` | 5.66 | `#f87171` on `#2a2b28` | 5.13 | 4.5 |
| Error text on surface | `#b91c1c` on `#ffffff` | 6.47 | `#f87171` on `#081410` | 6.79 | 4.5 |
| Success text on code surface (copied) | `#047857` on `#f1f5f4` | 4.99 | `#34d399` on `#061714` | 9.58 | 4.5 |
| Focus ring against page | `#006d60` on `#f8fbfa` | 6.01 | `#5ce8d6` on `#000000` | 13.97 | 3.0 |
| Focus ring against surface | `#006d60` on `#ffffff` | 6.26 | `#5ce8d6` on `#081410` | 12.50 | 3.0 |
| Focus gap against primary button | `#ffffff` on `#006d60` | 6.26 | `#000000` on `#006d60` | 3.36 | 3.0 |
| Strong border against surface | `#70847e` on `#ffffff` | 3.97 | `#5a746d` on `#081410` | 3.72 | 3.0 |
| Strong border against page | `#70847e` on `#f8fbfa` | 3.81 | `#5a746d` on `#000000` | 4.15 | 3.0 |
| Strong border against elevated surface | `#70847e` on `#ffffff` | 3.97 | `#5a746d` on `#0b211d` | 3.32 | 3.0 |
| Disabled text on disabled fill | `#6f837e` on `#ecf0ef` | 3.50 | `#697b76` on `#151f1c` | 3.77 | 3.0 |
| Chart series 1 on surface | `#006d60` on `#ffffff` | 6.26 | `#53e7ce` on `#081410` | 12.25 | 3.0 |
| Chart series 2 on surface | `#468223` on `#ffffff` | 4.69 | `#adcd62` on `#081410` | 10.45 | 3.0 |
| Chart series 4 on surface | `#59736b` on `#ffffff` | 5.14 | `#91a9a1` on `#081410` | 7.51 | 3.0 |
| Hairline against surface (decorative) | `#e7e9e8` on `#ffffff` | 1.22 | `#142823` on `#081410` | 1.21 | - |

The complete list is printed by `python tools/design/contrast_check.py` (add `--markdown`
for tables). When a component needs a pairing that is not declared in the script, add it to
`PAIRINGS` first.

### Tokens that differ from upstream

Token names were kept wherever the role is the same, so upstream components port by copying
their markup and classes. What changed:

| Upstream | Here | Why |
|---|---|---|
| `:root, [data-theme="dark"]` is the default | `:root, [data-theme="light"]` is the default | Light is the default theme. |
| `--line-strong` was a translucent 16 to 18 percent line | `--line-strong` is an opaque line at 3:1 or more | It is the border of fields and secondary buttons. Use the new `--line-mid` where the old strong line was only a divider (dialogs, keys, the selected segment). |
| `--btn-primary-bg` white or black (the theme's ink) | `--btn-primary-bg` teal, with new `--btn-primary-bg-hover`, `--btn-primary-bg-active`, `--btn-primary-line` | Teal is the primary action in both themes. |
| `--btn-primary-fill`, `--btn-fill`, `--btn-fill-hover` were gradients | flat colours | Measured contrast must hold over the whole button. |
| `--focus-ring` in the theme's ink | `--focus-ring` built from new `--focus-gap` and `--focus-color` | A teal two-tone ring that can be measured. |
| `--status-success`, `--status-warning`, `--status-error` had one value for both themes and sat on a dark pill in light | one value per theme, plus new `--status-*-bg` and `--status-error-line` | Status text passes on light surfaces without a backing pill. `--status-backing` remains and is `transparent`. |
| `--status-error-site` | removed, use `--status-error` | One error colour. |
| `--state-ok`, `--state-pending`, `--state-alert`, `--state-alert-bg` were greys | aliases of the status colours | State is shown with colour plus an icon or a word. |
| `--g0` to `--g12` true greys | the same names, tinted towards jade | Palette. |
| `--brand-tile`, `--brand-ink`, `--brand-tile-line`, `--brand-gray` | the same names with QUBIQOIN values; new `--brand-blue`, `--brand-blue-deep`, `--brand-blue-deeper`, `--brand-blue-light`, `--brand-white`, `--brand-black` | Brand. |
| `--mark-src` pointed at the upstream mark | points at `brand/qubiqoin-mark-blue.svg` | Brand. |
| (none) | `--accent`, `--accent-text`, `--accent-soft`, `--accent-line`, `--link`, `--link-hover` | Accent and links. |
| (none) | `--bg-code`, `--bg-disabled`, `--text-disabled`, `--line-disabled`, `--ink-2`, `--scrim`, `--chart-1` to `--chart-5`, `--chart-grid`, `--chart-fill`, `--grain-opacity` | Roles that were hard-coded or missing. |
| (none) | `--fs-*`, `--lh-*`, `--fw-*`, `--tracking-*`, `--space-*`, `--touch-min`, `--dur-*` | Type scale, space scale, touch target, durations. |
| `@font-face` with a weight range for the variable subset files | one rule per weight for every file | See Typography. |
| `window.fxToggleTheme()`, storage key `gk-theme` | `window.qbqToggleTheme()`, storage key `qbq-theme`; `fxToggleTheme` stays as an alias in `fx.js` | Naming. |
| Hover colours faded in over 0.18 s | colours change at once | Only opacity and transform are animated. |
| The skeleton shimmer animated `background-position` | a pseudo-element moved by `transform` | Same rule. |

## Typography

| Role | Typeface | Weights shipped | Token |
|---|---|---|---|
| Display: headlines, the wordmark, large figures | Space Grotesk | 600, 700 | `--font-display` |
| Interface: body, labels, controls | Inter | 400, 600 | `--font-sans` |
| Numbers in tables, hashes, addresses | JetBrains Mono | 400 | `--font-mono` |

The fonts are self-hosted in `design/assets/fonts/` (SIL Open Font License 1.1, texts
alongside). Latin, Latin Extended and Cyrillic are separate files selected by
`unicode-range`; Space Grotesk has no Cyrillic file and falls back to Inter. Chinese,
Japanese and Korean use system fonts. Use only the weights listed: Inter 500 or 700 and
JetBrains Mono 600 would be synthesised by the browser.

**One `@font-face` rule per weight.** Upstream declared the variable subset files with a
weight range (`font-weight: 400 600`) next to static files for 400 and 600. Chromium (Edge,
Chrome, WebView2) combines only faces whose descriptors are identical, picked the ranged
faces for weight 400, found no Latin letters in them and silently fell back to the system
font: with the upstream rules, Inter did not load at all in the preview. Here every file is
declared once per weight with a single value. After the change all five faces load, and
Latin, Latin Extended and Cyrillic text resolve to the bundled files at both weights
(checked with `document.fonts.load` in Edge).

Type scale (`--fs-*`): 12, 13, 14, 16 (body), 18, 22, 28, 36, 48, 64 px; figures 40 and
56 px (`--fs-figure`, `--fs-figure-lg`). Line heights 1.1, 1.3, 1.6. Display tracking
-0.035 em, headings -0.02 em, uppercase labels +0.06 em. Classes in `fx.css`: `.t-display`,
`.t-h1`, `.t-h2`, `.t-h3`, `.t-lead`, `.t-body`, `.t-small`, `.t-caption`, `.t-label`.

Numerals: `.tnum` switches the current font to tabular lining figures (Inter and Space
Grotesk both carry the `tnum` feature); `.num` and `.mono` use JetBrains Mono. `.figure` is
the large financial figure: Space Grotesk 700, tabular, never broken inside the number; its
`.unit` wraps under the number when the row is too narrow, and `.frac` mutes the fraction.

## Space, shape, controls

* Space: `--space-1` to `--space-20` = 4, 8, 12, 16, 20, 24, 32, 40, 48, 64, 80 px.
* Radii: 6 (`--radius-xs`, chips and keys), 8 (`--radius-sm`, controls), 12 (`--radius`,
  cards), 16 (`--radius-lg`, panels), 20 (`--radius-xl`, large bands). Pills are round.
* Control heights: 40 (`--ctl`), 32 (`--ctl-sm`), 48 (`--ctl-lg`). The minimum touch target
  is 44 (`--touch-min`): on coarse pointers `--ctl` and `--ctl-sm` both become 44 px.

## Components (`fx.css`)

| Class | What it is |
|---|---|
| `.glass`, `.card` | A card: solid surface, hairline, small shadow, cursor light on capable devices. |
| `.inset` | A tinted area inside a card. |
| `.float` | A layer over moving content (sticky header, menu): the only place with `backdrop-filter`. |
| `.dialog`, `.pop`, `.modal-backdrop` | Elevated panels and the scrim behind them. |
| `.btn`, `.btn-primary`, `.btn-ghost`, `.btn-danger`, `.btn-sm`, `.btn-lg`, `.btn-icon` | Buttons. `.is-hover`, `.is-active`, `.is-focus` pin a state for documentation and tests. |
| `input`, `select`, `textarea`, `.field`, `.field-hint`, `.field-error` | Fields. The border is the strong line; an invalid field (`aria-invalid="true"`) has a red border and a message with an icon. |
| `.seg`, `.tag`, `.kbd` | Segmented switch, tag (`.solid`, `.accent`), keyboard key. |
| `.pill` + `.ok` `.warn` `.bad` `.info`, `.notice`, `.dot` | Status. Always with an icon or a word. |
| `.hashbox`, `.hash`, `[data-copy]` | A long hash or address on the code surface with a copy button (`fx.js` copies and shows "Copied"). |
| `.figure`, `.tnum`, `.num`, `.mono` | Figures and numerals. |
| `.skel` | Loading placeholder. |
| `.gk-*`, `[data-tone]` | Chart parts (line, area, bars, grid, axis, tooltip); teal leads, `data-tone="1"` to `"5"` picks a series. |
| `.cmdk-*` | The search and command panel. |
| `.fx-bg`, `.reveal`, `.drift`, `.edge`, `.ink`, `.rail` | Page background, reveal on scroll, slow drift, bright edge, headline gradient, tab underline. |
| `.ic` | A 24 x 24 line icon drawn in the text colour. |

The chart and search-panel styles were ported from upstream to these tokens so that the
upstream `charts.js` and `cmdk.js` can be adopted later; those two scripts are not part of
this folder. The styles were checked on static markup in the preview, not with the scripts.

Focus: every focusable element shows the two-tone ring on `:focus-visible`. A transparent
outline sits under it so that forced-colours mode, which drops box shadows, still draws an
outline.

## Motion

* Only `opacity` and `transform` are animated or transitioned. Colours change at once.
  The one exception is named in the loader section.
* The page background is a CSS mesh and grid plus one 128 px grain tile; nothing else is
  loaded for it. The mesh breathes slowly by transform.
* `backdrop-filter` is used only on `.float`, `.modal-backdrop` and the search veil.
* `<html data-fx="low">` removes blur, the grain and every animation (mesh, shimmer, pulse,
  drift, reveal, button press, loader).
* `prefers-reduced-motion: reduce` stops the same animations.
* The cursor light runs only with a fine, hovering pointer, full effects and no reduced
  motion: one `pointermove` listener, one card touched per frame.

## Logo

The original QUBIQOIN mark consists of an open hexagonal ring and a separate
diagonal. The two paths sit on a 64 × 64 grid. The vertical strokes span 14
units each. The 45-degree tail runs from (25, 25) to (62, 62). The gap around
the tail keeps the shapes distinct in single-colour print.

### Colours and contrast

In filenames, “light” and “dark” refer to the background. Contrast ratios are
measured with the relative luminance calculation in `tools/design/contrast_check.py`.

| Background | Ring | Tail | Wordmark |
|---|---|---|---|
| Ink `#06120f` | Mint `#5ce8d6` (12.69:1) | Ice `#edfff9` (18.41:1) | Ice `#edfff9` |
| Frost `#f3f9f7` | Teal `#006d60` (5.87:1) | Jade `#009279` (3.66:1) | Ink `#0b231e` |

### Files

The vector originals in `design/assets/brand/` have no external references,
raster data or font dependency. The name is hand-drawn as vector outlines.
The generator in `tools/design/build_brand.py` defines both shapes and letters.

| File | Use |
|---|---|
| `qubiqoin-mark.svg` | A single colour inherited from the surrounding SVG. |
| `qubiqoin-mark-ink.svg`, `-white.svg`, `-blue.svg` | Fixed single-colour versions. |
| `qubiqoin-mark-on-light.svg`, `-on-dark.svg` | The two-colour Q on a transparent background. |
| `qubiqoin-tile-dark.svg`, `-light.svg`, `-blue.svg` | Rounded square tiles at three-quarter scale. The wallet window uses the dark tile. |
| `qubiqoin-tile-small.svg` | A larger Q on an ink tile for browser tabs and small icons. |
| `qubiqoin-wordmark-light.svg`, `-dark.svg` | QUBIQOIN lettering, 220 × 31. |
| `qubiqoin-lockup-horizontal-light.svg`, `-dark.svg` | Mark with lettering, 296 × 64. |

### Clear space and minimum sizes

Leave 14 units of clear space around the artwork, about 22% of the height of the
mark. Tiles include a margin. Use the mark at 16 px or larger on screen and
5 mm or larger in print. Use a minimum height of 16 px for the wordmark and
24 px for the combined logo. Keep the original proportions and colours.
The full usage statement is in `USAGE.txt` inside the brand kit.

### Raster outputs

| Folder | Files |
|---|---|
| `design/assets/brand/png/` | Single-colour marks from 16 to 1024 px, two-colour marks at 256 and 1024 px, tiles at 256, 512 and 1024 px, transparent and solid-background lettering and lockups. |
| `design/assets/icons/` | SVG, PNG and ICO favicons, native Windows icons at 16, 24, 32, 48, 64, 128 and 256 px, Apple touch icon, 128, 192 and 512 px app icons and a maskable 512 px icon. |
| `design/assets/icons/` | Social cards at 1200 × 630 and 1200 × 600, GitHub social preview at 1280 × 640, avatar at 1024 × 1024 and both README banners at 1280 × 320. |

The generator rasterises SVG with resvg. It outlines the social headline and
captions from the bundled fonts with fontTools. The globe mesh and orbit paths
are generated directly from projected coordinates. Web, desktop and extension
builds consume the checked-in artwork.

## Loader

`design/assets/loader/`: `qbq-loader.css`, `qbq-loader.js`, and `loader.html` with the
markup. The loader is the mark: a faint complete Q, over which the open ring is drawn
before the separate diagonal appears.

| Placement (`data-qbq-loader`) | Behaviour |
|---|---|
| `overlay` (websites) | Hidden unless `qbq-loader.js` has marked `<html class="qbq-loading">`, which it does only while the document is still being parsed. Removed at `DOMContentLoaded`, that is as soon as the page is interactive, or after a hard timeout of 4 s, whichever comes first; the element is then taken out of the document. A CSS-only failsafe hides it after 6 s should the script stop half way. Without JavaScript it never appears. The mark fades in only after 120 ms, so a fast page shows no loader at all. |
| `splash` (wallet) | Stays until the wallet calls `QbqLoader.done("Ready")`. |
| `inline` | Inside a card or panel. |

```js
QbqLoader.set({ status: "Checking network" });                    // indeterminate
QbqLoader.set({ status: "Verifying headers", progress: 0.42 });   // determinate, 0..1
QbqLoader.done("Ready");                                          // tail lands, splash leaves
```

In the determinate state the ring shows the fraction, a 4 px bar under the status line
repeats it (`role="progressbar"`, `aria-valuenow`), and the tail lands when the work is
done. The status line is a live region.

What is animated: the ring is drawn with `stroke-dashoffset` on one small SVG path (a
repaint of a 72 to 88 px box, no layout). This is the single exception to the rule of
opacity and transform; the ring cannot be revealed along its path by transform
alone. The tail, the fades and the progress bar use opacity and transform only. With
`prefers-reduced-motion: reduce`, or `data-fx="low"`, nothing moves: the complete mark is
shown and progress is carried by the bar and the text.

## Hero object: the Bloch sphere

The landing pages of both websites and the wallet's overview show one decorative object: a
Bloch sphere, the standard picture of the state of one qubit (the name of QBQ's base unit).
It replaced the turning coin with the Q.

| Part | What it is |
|---|---|
| Sphere | Thin glass: a faint body that darkens towards the edge, a fresnel rim, a 1 px outline and a thin bright arc inside the upper left edge. |
| Wireframe | Latitudes every 30 degrees and meridians every 30 degrees (half a step off the middle, ending at 72 degrees so they do not crowd the poles). The near side is drawn stronger than the far side, seen through the glass. The equator is the strongest line; the equatorial plane is a faint tint. |
| Poles | A dot at each pole on the vertical axis, labelled `\|0>` above and `\|1>` below in strokes (no font). The labels are left out when the slot is too small to read them (the wallet's emblems). |
| State vector | From the centre to the surface, in the text colour, with the tip as a small dot with a white core and a soft halo. Dashed lines drop from the tip to the equatorial plane and back to the centre (the textbook construction of the two angles). |
| Motion | Precession about the vertical axis, one turn in 26 s, with a slow nod of the polar angle (0.70 rad, plus or minus 0.12, period 41 s): the motion of a spin in a steady field. Under a third of a degree per frame. A trail on the surface shows the last 9.3 s of the path and fades with age. |
| Mark | The Q faces the reader throughout the animation. The live sphere uses teal on light and mint on dark. The renderer reserves a central exclusion radius of 51.6 grid units. The state vector’s tip stays outside that area throughout the pointer movement tested in `website/tests/bloch.test.mjs`. |
| Lattice | A faint skewed lattice of points behind the sphere, a nod to the lattice signatures (ML-DSA); dimmer through the glass, fading out before the edge of the slot. |
| Depth | Orthographic view from 0.30 rad above the equator; a soft shadow under the sphere; with a fine pointer the view leans up to 0.14 rad towards it and the lattice shifts the other way. |

The central Q uses mint on dark and teal on light. The lines, rim and lattice use `--accent`, the vector `--text-primary`,
labels, poles and dashed lines `--text-tertiary`, highlights `--brand-white` and
`--brand-blue-light`, the shadow `--text-primary` (light) or `--accent` (dark). How strong each
layer is depends on the theme; the numbers are `STRENGTH` in `website/shared/coin3d.js`, the
`--bl-*` properties in `website/shared/site.css` and `STRENGTH` in the wallet's `ui/coin.js`,
and a test keeps the three equal.

**Files.** `website/shared/coin3d.js` draws the live sphere with the site's own WebGL layer
(`gl.js`): one triangle that covers the canvas, and a fragment shader that works out every
part for each pixel (sphere, lines, trail, a distance field approximating the two shapes of the Q) with its own anti-aliasing. That is one draw call per frame, one 24-byte buffer and no
depth buffer. `website/bloch.py` draws the still picture, the same sphere at the moment the
motion starts, as inline SVG at build time, from the same numbers; the mark in it is the path
data of `design/assets/brand/qubiqoin-mark.svg`. The wallet embeds `coin3d.js` and `gl.js`
unchanged; its `ui/coin.js` builds the same still picture in the page and places the mark
file `qubiqoin-mark-on-light.svg` or `qubiqoin-mark-on-dark.svg`.

| Situation | What is shown |
|---|---|
| Effects on, motion allowed, WebGL available, a screen 760 px wide or more | The live sphere. The still picture is hidden only after a frame has been drawn. |
| `prefers-reduced-motion`, `data-fx="low"`, no WebGL, a shader that does not compile | The still picture. No WebGL context is created and no animation frame is requested. |
| Phones (under 760 px) | Neither: the first screen belongs to the action and the price, as before. |

Performance: at most about 60 drawings a second, also on 120 and 240 Hz displays; no drawing
while the canvas is off screen or the tab is hidden (`IntersectionObserver`,
`visibilitychange`); no layout read per frame except one after a pointer move; resolution
capped at 2x. Measured in headless Edge on an Intel UHD Graphics 770 (integrated): 1.1 ms per
frame at 400 x 400 device pixels and 2.1 ms at 800 x 800, each including about 1 to 1.5 ms of
the read-back used to time it; 60 drawings a second, no layout and no style recalculation
during the loop.

## Landing pages

qubiqoin.com's home is a working page as well as an introduction. Its order, top to bottom:

| Section | What it is | Data |
|---|---|---|
| Hero | Headline, the Bloch sphere, two actions; below them the price card and the explorer's search box side by side (stacked under 1,000 px, price first so it stays on a phone's first screen) | price.js |
| Network strip | Seven figures: height, hashrate, difficulty (exact, from the API's decimal string), average block time, DNA observed, issued of 21,000,000, mempool | `/v1/info` (site.js), `/v1/netmap` `nodes_total` (home.js) |
| Latest blocks and transactions | Two lists of six rows; waiting transactions first, then those of the latest blocks that carry any; every row links to the explorer | `/v1/blocks`, `/v1/mempool`, `/v1/block/{h}` |
| DNA Map | The globe of `netmap3d.js` with the counts per country; the flat map of `network.js` where 3D may not run | `/v1/netmap` |
| Why post-quantum | The two signature cards with the sizes from the specification, the rule, and the PQ-DUAL diagram | build time |
| Mining | A wallet screenshot, the reward rule in one sentence, and a calculator teaser (`calc.js`) fed by the live hashrate and subsidy | `/v1/info` |
| Emission | Four facts and the 3D bars of `emission3d.js` | build time; the current height when known |
| Q-ID, wallet, integrators, comparison, security and audits, open source and founder | Static text, two wallet screenshots, links to the internal review reports | none |

qubiqoin.org's home has the same hero cards (price and search) and the same network strip,
then its own software sections.

**Search.** A GET form to `/explorer/` with the text in `q`. The explorer classifies it with
its own `search()`, so there is one parser; it works without script and before launch (the
explorer then states its pre-launch state). home.js submits by navigation, so the form on
qubiqoin.org reaches qubiqoin.com whatever `form-action` the server sets, and carries the
chosen theme. `/` focuses the box on every page that has one (site.js), the explorer included.

**States.** Every live block starts with the text the build wrote: pre-launch before launch,
"Network data unavailable" when the DNA does not answer after it. The strip keeps its labels
with a dash and the reason above them. A development or test network is named next to every
live figure.

**Weight.** Nothing below the first screen is fetched or drawn before it comes near it: the
lists load within 300 px, the globe and its modules within 200 px, the emission bars within
400 px (`IntersectionObserver`). Every loop stops off screen and in a hidden tab (`gl.js`).
With effects off or reduced motion no WebGL context is made for the globe or the bars and the
flat pictures stay. Wallet screenshots are WebP, 960 px wide, under 60 kB, lazy-loaded with
their size declared.

**Surfaces.** The search card and the signature cards carry a faint accent gradient from
`--accent-soft` into the card colour; cards over bands use `--glass-rim` with `--shadow-card`
or `--shadow-pop`; sections alternate between the page and `.band.tint` with the drifting grid.
Brand illustrations and logos use the colours in the logo table.

## Preview

`design/preview/index.html` is a self-contained page (relative paths, strict CSP) showing
both themes with a toggle, the colour roles read live from the tokens, the type scale,
buttons in every state, fields, cards, a balance figure, status pills and notices, a long
hash with a copy button, a chart, the search panel, the logo at all sizes on light and
dark, the construction grid and the loader. `?theme=dark`, `?fx=low` and `?capture=1`
(freeze motion) are read by `preview-init.js` for screenshots only.

`design/preview/screens/` holds screenshots in light and dark at 1280 px and 390 px wide,
taken with headless Chromium by `tools/design/render_preview.mjs`. The same script
reports, for each of the four runs, horizontal overflow, elements outside the viewport,
clipped controls, touch targets under 44 px at phone width, broken images, console and CSP
errors, and whether the loader overlay was removed; it exits non-zero on any of them.

## Regenerating everything

Use Python 3.10 or newer, Node 22 and Chromium. Set `QBQ_BROWSER` to a local
Chromium executable to override the default. Website and Chrome packaging use
the Python standard library. Regenerating the actual artwork also needs the
packages listed below.

```
python -m pip install resvg-py==0.5.0 "fonttools[woff]==4.69.1"
python tools/design/build_brand.py        # SVG, PNG, ICO, social and GitHub artwork
python tools/design/contrast_check.py     # contrast table; exit 1 on any failure
node   tools/design/test_scripts.mjs      # theme-init.js and qbq-loader.js behaviour
node   tools/design/render_preview.mjs    # screenshots and layout checks
python tools/design/build_brand_kit.py    # design/dist/qubiqoin-brand-kit.zip
```

| To change | Edit | Then run |
|---|---|---|
| The mark | `RING` and `TAIL` in `tools/design/build_brand.py`, plus loader, Q-ID canvas and shader paths | `build_brand.py`, `build_brand_kit.py` |
| Wordmark layout or colours | `LETTERS` and `lockup` in `tools/design/build_brand.py` | `build_brand.py` |
| Social cards, banners, icon sizes | `tools/design/build_brand.py` | `build_brand.py` |
| A colour or any token | `design/assets/tokens.css` | `contrast_check.py`, `render_preview.mjs`, `build_brand_kit.py` |
| A pairing a component relies on | `PAIRINGS` in `tools/design/contrast_check.py` | `contrast_check.py` |

The brand archive uses sorted entries, a fixed timestamp and normalised line endings.
Rebuilding from the same assets produces the same ZIP with the same Python and zlib versions.

The brand kit contains the logos (SVG and PNG), icons, banners, the Latin font files with
their licences, `brand-guide.html` and `brand-guide.md` (colours and contrast read from the
token file at build time), `USAGE.txt` and `SHA256SUMS.txt`.

## Origin

`tokens.css`, `fx.css`, `fx.js` and `theme-init.js` are adapted from the design files of
Genoryn Krypton, the upstream project (see `NOTICE` and `docs/third-party-licenses.md`).
The palette, the theme default, the logo, the loader, the tools and this document are
QUBIQOIN work. Nothing of the upstream mark, its paths or its imagery is used.
