# Design system

QUBIQOIN (ticker QBQ, QUBIQOIN Network, base unit: qubit) has one visual system for the
desktop wallet and both websites. This document describes it, records the measured contrast
of every colour pairing that carries meaning, and says how each file is regenerated.

* Primary line: "Open money. Built to endure."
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
5. **Restraint.** One accent colour. Effects are quiet and optional: a faint navy mesh, a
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

Blue, white and black, with greys tinted towards navy. Blue is the only accent.

| Name | Value | Use |
|---|---|---|
| QUBIQOIN Blue | `#2563eb` | The mark, primary buttons (white text, both themes), focus and accent on light |
| Blue, deep | `#1d4ed8` | Primary hover; links and accent text on light |
| Blue, deeper | `#1e40af` | Primary pressed; link hover on light |
| Blue, light | `#7aa7ff` | Accent, links and focus on dark |
| Ink | `#0b1222` | Text on light; elevated surface on dark |
| White | `#ffffff` | Surface on light; text on dark |
| Black | `#000000` | Page on dark |

White text on `#3b82f6` measures 3.68:1 and is therefore not used for button text. The
primary button is `#2563eb` (5.17:1 with white) and gets darker, never lighter, when hovered
or pressed.

### Token values

| Token | Light | Dark |
|---|---|---|
| `--bg-app` (page) | `#f7f9fc` | `#000000` |
| `--bg-card` (surface) | `#ffffff` | `#060a14` |
| `--bg-card-2` | `#ffffff` | `#080d1a` |
| `--bg-pop` (elevated surface) | `#ffffff` | `#0b1222` |
| `--bg-inset` | `rgba(11, 18, 34, .035)` | `rgba(120, 160, 255, .045)` |
| `--bg-raised` | `rgba(11, 18, 34, .06)` | `rgba(120, 160, 255, .09)` |
| `--bg-hover` | `rgba(11, 18, 34, .05)` | `rgba(120, 160, 255, .07)` |
| `--bg-field` | `#ffffff` | `#03060d` |
| `--bg-code` (code and mono surface) | `#eef2f8` | `#0a1020` |
| `--bg-disabled` | `#e9edf3` | `#0e1526` |
| `--bg-float` | `rgba(255, 255, 255, .88)` | `rgba(6, 10, 20, .84)` |
| `--bg-float-low` | `#ffffff` | `#080d1a` |
| `--bg-solid` | `#f7f9fc` | `#060a14` |
| `--text-primary` | `#0b1222` | `#ffffff` |
| `--text-secondary` | `#414d63` | `#a9b4c8` |
| `--text-tertiary` (muted) | `#5d687c` | `#8490a8` |
| `--text-disabled` | `#76819a` | `#6b7690` |
| `--ink-2` (far end of the headline gradient) | `#33415c` | `#9fb4dc` |
| `--line` (hairline, decorative) | `rgba(11, 18, 34, .10)` | `rgba(120, 160, 255, .10)` |
| `--line-mid` (dialogs, selected segment) | `rgba(11, 18, 34, .20)` | `rgba(120, 160, 255, .20)` |
| `--line-strong` (border of controls) | `#7b869b` | `#5a6a8c` |
| `--line-solid` | `#e3e8f0` | `#111a2e` |
| `--line-disabled` | `#d5dbe6` | `#1d2843` |
| `--btn-primary-bg` | `#2563eb` | `#2563eb` |
| `--btn-primary-bg-hover` | `#1d4ed8` | `#1d4ed8` |
| `--btn-primary-bg-active` | `#1e40af` | `#1e40af` |
| `--btn-primary-text` | `#ffffff` | `#ffffff` |
| `--btn-primary-line` | `transparent` | `#5b8def` |
| `--btn-fill` (secondary button) | `#ffffff` | `#0b1222` |
| `--btn-fill-hover` | `#f1f4f9` | `#131c31` |
| `--danger-bg` / `--danger-bg-hover` / `--danger-text` | `#b91c1c` / `#991b1b` / `#ffffff` | `#b91c1c` / `#991b1b` / `#ffffff` |
| `--accent` | `#2563eb` | `#7aa7ff` |
| `--accent-text` | `#1d4ed8` | `#7aa7ff` |
| `--accent-soft` | `rgba(37, 99, 235, .09)` | `rgba(122, 167, 255, .13)` |
| `--accent-line` | `rgba(37, 99, 235, .38)` | `rgba(122, 167, 255, .42)` |
| `--link` / `--link-hover` | `#1d4ed8` / `#1e40af` | `#7aa7ff` / `#a5c3ff` |
| `--focus-color` / `--focus-gap` | `#2563eb` / `#ffffff` | `#7aa7ff` / `#000000` |
| `--status-success` / `-bg` / `-line` | `#047857` / `#e7f7ef` / `#9ad9bd` | `#34d399` / `rgba(52, 211, 153, .12)` / `#164e3b` |
| `--status-warning` / `-bg` / `-line` | `#92400e` / `#fff4d6` / `#efcb74` | `#fbbf24` / `rgba(251, 191, 36, .12)` / `#5a4512` |
| `--status-error` / `-bg` / `-line` | `#b91c1c` / `#fdecec` / `#f0b1b1` | `#f87171` / `rgba(248, 113, 113, .13)` / `#6b2530` |
| `--chart-1` to `--chart-5` | `#2563eb` `#0891b2` `#1e3a8a` `#64748b` `#b45309` | `#4f8bff` `#22d3ee` `#b7ccff` `#8490a8` `#fbbf24` |
| `--chart-grid` / `--chart-fill` | `rgba(11, 18, 34, .10)` / `rgba(37, 99, 235, .16)` | `rgba(120, 160, 255, .12)` / `rgba(79, 139, 255, .2)` |
| `--scrim` (overlay behind dialogs) | `rgba(11, 18, 34, .48)` | `rgba(0, 0, 0, .68)` |
| `--shadow-card` | `0 1px 2px rgba(11, 18, 34, .05), 0 14px 30px -22px rgba(11, 18, 34, .22)` | `0 1px 0 rgba(0, 0, 0, .5), 0 22px 44px -30px rgba(0, 0, 0, .9)` |
| `--shadow-pop` | `0 0 0 1px rgba(11, 18, 34, .06), 0 24px 60px -14px rgba(11, 18, 34, .28), 0 8px 20px -8px rgba(11, 18, 34, .14)` | `0 0 0 1px rgba(120, 160, 255, .08), 0 24px 70px -12px rgba(0, 0, 0, .85), 0 8px 24px -8px rgba(0, 0, 0, .7)` |

The focus ring is `--focus-ring`: 2 px of `--focus-gap`, then 2 px of `--focus-color`.

Two starting values were changed after measuring. The suggested dark muted grey `#76819a`
measures 4.21:1 on a raised row inside an elevated surface, below 4.5:1, so muted text on
dark is `#8490a8`. The accent `#2563eb` measures 4.34:1 as text on its own tint over the
light page, so words set in the accent use `--accent-text` (`#1d4ed8`) and `--accent` is
kept for marks and indicators.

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
| Body text on page | `#0b1222` on `#f7f9fc` | 17.72 | `#ffffff` on `#000000` | 21.00 | 4.5 |
| Body text on surface | `#0b1222` on `#ffffff` | 18.69 | `#ffffff` on `#060a14` | 19.79 | 4.5 |
| Body text on elevated surface | `#0b1222` on `#ffffff` | 18.69 | `#ffffff` on `#0b1222` | 18.69 | 4.5 |
| Body text on code surface | `#0b1222` on `#eef2f8` | 16.63 | `#ffffff` on `#0a1020` | 18.96 | 4.5 |
| Secondary text on page | `#414d63` on `#f7f9fc` | 8.07 | `#a9b4c8` on `#000000` | 10.05 | 4.5 |
| Secondary text on surface | `#414d63` on `#ffffff` | 8.51 | `#a9b4c8` on `#060a14` | 9.47 | 4.5 |
| Secondary text on inset (on the page) | `#414d63` on `#eff1f4` | 7.52 | `#a9b4c8` on `#05070b` | 9.63 | 4.5 |
| Secondary text on raised (in a card) | `#414d63` on `#f0f1f2` | 7.52 | `#a9b4c8` on `#101829` | 8.51 | 4.5 |
| Muted text on page | `#5d687c` on `#f7f9fc` | 5.33 | `#8490a8` on `#000000` | 6.54 | 4.5 |
| Muted text on surface | `#5d687c` on `#ffffff` | 5.62 | `#8490a8` on `#060a14` | 6.16 | 4.5 |
| Muted text on elevated surface | `#5d687c` on `#ffffff` | 5.62 | `#8490a8` on `#0b1222` | 5.82 | 4.5 |
| Muted text on inset (on the page) | `#5d687c` on `#eff1f4` | 4.96 | `#8490a8` on `#05070b` | 6.26 | 4.5 |
| Muted text on raised (in elevated) | `#5d687c` on `#f0f1f2` | 4.97 | `#8490a8` on `#151f36` | 5.11 | 4.5 |
| Placeholder on field | `#5d687c` on `#ffffff` | 5.62 | `#8490a8` on `#03060d` | 6.31 | 4.5 |
| Headline gradient end on page | `#33415c` on `#f7f9fc` | 9.71 | `#9fb4dc` on `#000000` | 10.04 | 3.0 |
| Primary button text, default | `#ffffff` on `#2563eb` | 5.17 | `#ffffff` on `#2563eb` | 5.17 | 4.5 |
| Primary button text, hover | `#ffffff` on `#1d4ed8` | 6.70 | `#ffffff` on `#1d4ed8` | 6.70 | 4.5 |
| Primary button text, active | `#ffffff` on `#1e40af` | 8.72 | `#ffffff` on `#1e40af` | 8.72 | 4.5 |
| Primary button edge on surface, default | `#2563eb` on `#ffffff` | 5.17 | `#5b8def` on `#060a14` | 6.13 | 3.0 |
| Primary button edge on elevated, active | `#1e40af` on `#ffffff` | 8.72 | `#5b8def` on `#0b1222` | 5.78 | 3.0 |
| Secondary button text | `#0b1222` on `#ffffff` | 18.69 | `#ffffff` on `#0b1222` | 18.69 | 4.5 |
| Danger button text | `#ffffff` on `#b91c1c` | 6.47 | `#ffffff` on `#b91c1c` | 6.47 | 4.5 |
| Link on page | `#1d4ed8` on `#f7f9fc` | 6.35 | `#7aa7ff` on `#000000` | 8.80 | 4.5 |
| Link on surface | `#1d4ed8` on `#ffffff` | 6.70 | `#7aa7ff` on `#060a14` | 8.29 | 4.5 |
| Link on code surface | `#1d4ed8` on `#eef2f8` | 5.96 | `#7aa7ff` on `#0a1020` | 7.94 | 4.5 |
| Accent text on its tint (on the page) | `#1d4ed8` on `#e4ecfa` | 5.63 | `#7aa7ff` on `#101621` | 7.61 | 4.5 |
| Accent indicator on its tint (in a card) | `#2563eb` on `#ebf1fd` | 4.56 | `#7aa7ff` on `#151e33` | 6.93 | 3.0 |
| Success text on its tint (in a card) | `#047857` on `#e7f7ef` | 4.95 | `#34d399` on `#0c2224` | 8.60 | 4.5 |
| Success text on surface | `#047857` on `#ffffff` | 5.48 | `#34d399` on `#060a14` | 10.29 | 4.5 |
| Warning text on its tint (in a card) | `#92400e` on `#fff4d6` | 6.47 | `#fbbf24` on `#232016` | 9.77 | 4.5 |
| Warning text on surface | `#92400e` on `#ffffff` | 7.09 | `#fbbf24` on `#060a14` | 11.85 | 4.5 |
| Error text on its tint (in a card) | `#b91c1c` on `#fdecec` | 5.66 | `#f87171` on `#251720` | 6.19 | 4.5 |
| Error text on its tint (elevated) | `#b91c1c` on `#fdecec` | 5.66 | `#f87171` on `#2a1e2c` | 5.74 | 4.5 |
| Error text on surface | `#b91c1c` on `#ffffff` | 6.47 | `#f87171` on `#060a14` | 7.15 | 4.5 |
| Success text on code surface (copied) | `#047857` on `#eef2f8` | 4.88 | `#34d399` on `#0a1020` | 9.86 | 4.5 |
| Focus ring against page | `#2563eb` on `#f7f9fc` | 4.90 | `#7aa7ff` on `#000000` | 8.80 | 3.0 |
| Focus ring against surface | `#2563eb` on `#ffffff` | 5.17 | `#7aa7ff` on `#060a14` | 8.29 | 3.0 |
| Focus gap against primary button | `#ffffff` on `#2563eb` | 5.17 | `#000000` on `#2563eb` | 4.06 | 3.0 |
| Strong border against surface | `#7b869b` on `#ffffff` | 3.67 | `#5a6a8c` on `#060a14` | 3.65 | 3.0 |
| Strong border against page | `#7b869b` on `#f7f9fc` | 3.48 | `#5a6a8c` on `#000000` | 3.88 | 3.0 |
| Strong border against elevated surface | `#7b869b` on `#ffffff` | 3.67 | `#5a6a8c` on `#0b1222` | 3.45 | 3.0 |
| Disabled text on disabled fill | `#76819a` on `#e9edf3` | 3.32 | `#6b7690` on `#0e1526` | 4.00 | 3.0 |
| Chart series 1 on surface | `#2563eb` on `#ffffff` | 5.17 | `#4f8bff` on `#060a14` | 6.10 | 3.0 |
| Chart series 2 on surface | `#0891b2` on `#ffffff` | 3.68 | `#22d3ee` on `#060a14` | 10.95 | 3.0 |
| Chart series 4 on surface | `#64748b` on `#ffffff` | 4.76 | `#8490a8` on `#060a14` | 6.16 | 3.0 |
| Hairline against surface (decorative) | `#e7e7e9` on `#ffffff` | 1.23 | `#11192c` on `#060a14` | 1.13 | - |

The complete list is printed by `python tools/design/contrast_check.py` (add `--markdown`
for tables). When a component needs a pairing that is not declared in the script, add it to
`PAIRINGS` first.

The blue mark itself (`#2563eb`) measures 4.90:1 on the light page, 5.17:1 on white, and
4.06:1, 3.83:1 and 3.62:1 on the dark page, surface and elevated surface.

### Tokens that differ from upstream

Token names were kept wherever the role is the same, so upstream components port by copying
their markup and classes. What changed:

| Upstream | Here | Why |
|---|---|---|
| `:root, [data-theme="dark"]` is the default | `:root, [data-theme="light"]` is the default | Light is the default theme. |
| `--line-strong` was a translucent 16 to 18 percent line | `--line-strong` is an opaque line at 3:1 or more | It is the border of fields and secondary buttons. Use the new `--line-mid` where the old strong line was only a divider (dialogs, keys, the selected segment). |
| `--btn-primary-bg` white or black (the theme's ink) | `--btn-primary-bg` blue, with new `--btn-primary-bg-hover`, `--btn-primary-bg-active`, `--btn-primary-line` | Blue is the primary action in both themes. |
| `--btn-primary-fill`, `--btn-fill`, `--btn-fill-hover` were gradients | flat colours | Measured contrast must hold over the whole button. |
| `--focus-ring` in the theme's ink | `--focus-ring` built from new `--focus-gap` and `--focus-color` | A blue two-tone ring that can be measured. |
| `--status-success`, `--status-warning`, `--status-error` had one value for both themes and sat on a dark pill in light | one value per theme, plus new `--status-*-bg` and `--status-error-line` | Status text passes on light surfaces without a backing pill. `--status-backing` remains and is `transparent`. |
| `--status-error-site` | removed, use `--status-error` | One error colour. |
| `--state-ok`, `--state-pending`, `--state-alert`, `--state-alert-bg` were greys | aliases of the status colours | State is shown with colour plus an icon or a word. |
| `--g0` to `--g12` true greys | the same names, tinted towards navy | Palette. |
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
| `.gk-*`, `[data-tone]` | Chart parts (line, area, bars, grid, axis, tooltip); blue leads, `data-tone="1"` to `"5"` picks a series. |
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

The mark is original QUBIQOIN artwork written by hand as SVG path data: a letter Q made of
two shapes, a squared ring and a short diagonal bar that crosses its lower right corner.
The two shapes are also a quiet reference to the two independent signatures every QUBIQOIN
spend requires; in the loader they arrive one after the other.

### Construction

The grid is 64 x 64 units. At 16 px one pixel is exactly four units, and every straight
edge of the mark lies on a multiple of four.

| Part | Geometry (units) | At 16 px |
|---|---|---|
| Margin | 4 on every side; the artwork spans 4 to 60 | 1 px |
| Ring, outer | square from 4 to 56 (52 wide), corner radius 20 | 13 px |
| Ring, counter | square from 16 to 44 (28 wide), corner radius 8 | 7 px |
| Ring, stroke | 12 everywhere (the corner radii are concentric: 20 - 12 = 8) | 3 px |
| Tail | the band within 8 units of the 45 degree diagonal, cut by the square from 36 to 60: a hexagon (36,36) (44,36) (60,52) (60,60) (52,60) (36,44) | 6 px square, 2 px either side of the diagonal |
| Tail weight | 11.3 across (8 x 1.414), a little lighter than the 12 unit ring so the diagonal does not look heavier | |

The inner corner of the tail, (36,36), is the centre of both lower right corner arcs of the
ring, so the tail replaces the rounded inner corner of the counter with a square notch and
leaves the ring at its outer corner. The centre line of the ring is the rounded square from
10 to 50 with corner radius 14, which is what the loader strokes.

```
<path d="M24 4H36A20 20 0 0 1 56 24V36A20 20 0 0 1 36 56H24A20 20 0 0 1 4 36V24A20 20 0 0 1 24 4Z
         M24 16A8 8 0 0 0 16 24V36A8 8 0 0 0 24 44H36A8 8 0 0 0 44 36V24A8 8 0 0 0 36 16Z"/>
<path d="M36 36H44L60 52V60H52L36 44Z"/>
```

### Why this construction

Five constructions were drawn and rendered at 16, 32, 64 and 512 px before choosing:
a round ring with a crossing tail (in several weights and tail ends), a ring opened by
a slot with the bar passing through it, a ring with the bar knocked out where it crosses,
a ring split into two halves, and the squared ring. At 16 px the slot, the knock-out and the
split all dissolved into grey pixels at the lower right. The round ring stayed legible, but
in a browser tab it read as a magnifying glass, the search icon. The squared ring was the
clearest: its sides are pixel-exact at 16 px (only the corners are anti-aliased), it cannot
be taken for a search icon, and it sits well next to the squarish capitals of Space Grotesk
in the wordmark. The rejected drawings are not in the repository.

### Files

All SVGs have a `viewBox`, a `<title>`, `role="img"`, no raster data, no editor metadata and
no external reference. In file names, "light" and "dark" name the background the file is
made for.

| File | Content |
|---|---|
| `qubiqoin-mark.svg` | One colour, `currentColor`. |
| `qubiqoin-mark-blue.svg` | `#2563eb`. |
| `qubiqoin-mark-on-light.svg` | Ink `#0b1222`, for light backgrounds. |
| `qubiqoin-mark-on-dark.svg` | White, for dark backgrounds. |
| `qubiqoin-tile-blue.svg` | App tile: white mark at 3/4 scale on a blue rounded square (radius 14 of 64). Used at 48 px and above. |
| `qubiqoin-tile-small.svg` | Small tile: the mark at full scale on a blue square with radius 8. Used from 16 to 32 px, where the 3/4 scale mark would have 2.25 px strokes and blur. |
| `qubiqoin-tile-light.svg`, `qubiqoin-tile-dark.svg` | Blue mark on a white tile; white mark on a near-black tile; both with a 1 unit border. |
| `qubiqoin-wordmark-light.svg`, `-dark.svg` | Mark + QUBIQOIN. 260 x 64. |
| `qubiqoin-lockup-horizontal-light.svg`, `-dark.svg` | Mark + QUBIQOIN + the primary line. 234 x 64. |

The four mark files and the four tiles are hand-written. The wordmarks and lockups are
generated by `tools/design/build_wordmark.py`, which reads the two paths of
`qubiqoin-mark.svg` and never redraws them. **The text is stored as outlines**, taken from
the bundled Space Grotesk 700 (the name) and Inter 400 (the primary line) with fontTools, so
these files have no font dependency. Layout: advance widths plus the pair kerning of the
font's `kern` feature, with 2 percent tracking on the name. In the wordmark the cap height
of the name is 28 units, the height of the Q's counter, and sits on the counter's lines
(16 to 44); the name starts 12 units, one ring stroke, after the tail. In the lockup the
primary line is sized so that it is exactly as wide as the name.

On dark backgrounds the wordmark keeps the blue mark with a white name; where more contrast
is needed use the white mark.

### Clear space and minimum sizes

* Clear space: the thickness of the ring, 12 units (3/16 of the canvas height), on every
  side, measured from the artwork. The tiles contain their own margin.
* Minimum size: mark 16 px on screen and 5 mm in print; tile 16 px (small tile up to
  32 px); wordmark 20 px high and 8 mm; lockup with the primary line 64 px high and 20 mm.
* Do not redraw, stretch, rotate, mirror or recolour the mark, add effects, set the name in
  another typeface, or put the mark inside another shape. The full list and the statement on
  using the name and marks are in `USAGE.txt` in the brand kit.

### Raster outputs

All built by `tools/design/build_brand.py`; none is edited by hand.

| Folder | Files |
|---|---|
| `design/assets/brand/png/` | Mark in blue, white and ink at 16, 32, 48, 64, 128, 192, 256, 512, 1024 px (27 files); tiles blue, dark, light at 256, 512, 1024 (9); wordmarks at 1200 px and lockups at 1600 px wide, transparent and on their background (8). |
| `design/assets/icons/` | `favicon.ico` (16, 32, 48) and `favicon-16/32/48.png`; `qubiqoin.ico` for the wallet executable and installer (16, 24, 32, 48, 64, 128, 256; 32-bit BMP entries, PNG at 256); `apple-touch-icon.png` (180, opaque, full bleed); `icon-192.png`, `icon-512.png` (app icon, transparent corners); `icon-maskable-512.png` (full bleed, mark at 0.625 scale: its farthest pixel is 197 px from the centre, inside the 205 px safe radius); `og-image.png` 1200 x 630; `twitter-card.png` 1200 x 600; `github-social-preview.png` 1280 x 640; `readme-banner-dark.png` and `readme-banner-light.png` 1280 x 320. |
| `design/assets/noise.png` | Grain tile, fixed random seed. |

Text in the rasters comes from the bundled fonts through the same outline code as the
wordmark. The rasteriser (`tools/design/svgraster.py`) supports only the narrow SVG subset
the brand files use (filled paths, circles and rectangles, solid colours, simple transforms)
and refuses anything else. It computes exact winding at every sample centre on a canvas 4 to
64 times larger than the output and averages with a box filter; `python
tools/design/svgraster.py` runs its self-test. Compared with Microsoft Edge rendering the
same SVG at the same pixel position, straight edges and filled pixels are identical; pixels
on the curved corners differ by up to 0.18 coverage at 16 px because Edge quantises
anti-aliasing to quarter steps there, while this rasteriser's coverage is exact.

## Loader

`design/assets/loader/`: `qbq-loader.css`, `qbq-loader.js`, and `loader.html` with the
markup. The loader is the mark: a faint complete Q, over which the ring is drawn clockwise
from the lower right and the tail then lands on the joint.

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
opacity and transform; a rounded square cannot be revealed along its path by transform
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
| Mark | The mark at the centre, facing the reader: never turned, stretched or recoloured (`--brand-blue`), at 0.24 of the radius and never under 16 px, with its clear space (its farthest point plus one ring stroke, 51.6 of its 64 units) kept free of every line. The parameters are chosen so that the vector's tip never enters that space, also with the pointer's lean (checked by `website/tests/bloch.test.mjs`). The logo rule against putting the mark inside another shape is about badges and containers; the sphere is a drawing around the mark's clear space, not a frame for it. |
| Lattice | A faint skewed lattice of points behind the sphere, a nod to the lattice signatures (ML-DSA); dimmer through the glass, fading out before the edge of the slot. |
| Depth | Orthographic view from 0.30 rad above the equator; a soft shadow under the sphere; with a fine pointer the view leans up to 0.14 rad towards it and the lattice shifts the other way. |

Colours come only from tokens: lines, rim and lattice `--accent`, the vector `--text-primary`,
labels, poles and dashed lines `--text-tertiary`, highlights `--brand-white` and
`--brand-blue-light`, the shadow `--text-primary` (light) or `--accent` (dark). How strong each
layer is depends on the theme; the numbers are `STRENGTH` in `website/shared/coin3d.js`, the
`--bl-*` properties in `website/shared/site.css` and `STRENGTH` in the wallet's `ui/coin.js`,
and a test keeps the three equal.

**Files.** `website/shared/coin3d.js` draws the live sphere with the site's own WebGL layer
(`gl.js`): one triangle that covers the canvas, and a fragment shader that works out every
part for each pixel (sphere, lines, trail, the mark as a distance field of its two exact
shapes) with its own anti-aliasing. That is one draw call per frame, one 24-byte buffer and no
depth buffer. `website/bloch.py` draws the still picture, the same sphere at the moment the
motion starts, as inline SVG at build time, from the same numbers; the mark in it is the path
data of `design/assets/brand/qubiqoin-mark.svg`. The wallet embeds `coin3d.js` and `gl.js`
unchanged; its `ui/coin.js` builds the same still picture in the page and places the mark
file `qubiqoin-mark-blue.svg`.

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
No colour is used that the token file does not define.

## Preview

`design/preview/index.html` is a self-contained page (relative paths, strict CSP) showing
both themes with a toggle, the colour roles read live from the tokens, the type scale,
buttons in every state, fields, cards, a balance figure, status pills and notices, a long
hash with a copy button, a chart, the search panel, the logo at all sizes on light and
dark, the construction grid and the loader. `?theme=dark`, `?fx=low` and `?capture=1`
(freeze motion) are read by `preview-init.js` for screenshots only.

`design/preview/screens/` holds screenshots in light and dark at 1280 px and 390 px wide,
taken with headless Microsoft Edge by `tools/design/render_preview.mjs`. The same script
reports, for each of the four runs, horizontal overflow, elements outside the viewport,
clipped controls, touch targets under 44 px at phone width, broken images, console and CSP
errors, and whether the loader overlay was removed; it exits non-zero on any of them.

## Regenerating everything

Requirements: Python 3 with Pillow, numpy and fontTools (with brotli, for WOFF2); Node 22
and a Chromium browser (Microsoft Edge on Windows) for the screenshots. No native graphics
library is needed.

```
python tools/design/build_brand.py        # wordmark and lockup SVGs, all PNG and ICO files, noise.png
python tools/design/contrast_check.py     # contrast table; exit 1 on any failure
python tools/design/svgraster.py          # rasteriser self-test
node   tools/design/test_scripts.mjs      # theme-init.js and qbq-loader.js behaviour
node   tools/design/render_preview.mjs    # screenshots and layout checks
python tools/design/build_brand_kit.py    # design/dist/qubiqoin-brand-kit.zip
```

| To change | Edit | Then run |
|---|---|---|
| The mark | `design/assets/brand/qubiqoin-mark*.svg` and the `qubiqoin-tile-*.svg` files (the same two paths; the app tiles hold them at 3/4 scale, moved by 9 units) and the paths in `loader.html` | `build_brand.py`, `build_brand_kit.py` |
| Wordmark layout or colours | constants at the top of `tools/design/build_wordmark.py` | `build_brand.py` |
| Social cards, banners, icon sizes | `tools/design/build_brand.py` | `build_brand.py` |
| A colour or any token | `design/assets/tokens.css` | `contrast_check.py`, `render_preview.mjs`, `build_brand_kit.py` |
| A pairing a component relies on | `PAIRINGS` in `tools/design/contrast_check.py` | `contrast_check.py` |

`build_brand.py` and `build_brand_kit.py` are deterministic: two runs give byte-identical
files, and the zip has sorted entries with a fixed timestamp.

The brand kit contains the logos (SVG and PNG), icons, banners, the Latin font files with
their licences, `brand-guide.html` and `brand-guide.md` (colours and contrast read from the
token file at build time), `USAGE.txt` and `SHA256SUMS.txt`.

## Origin

`tokens.css`, `fx.css`, `fx.js` and `theme-init.js` are adapted from the design files of
Genoryn Krypton, the upstream project (see `NOTICE` and `docs/third-party-licenses.md`).
The palette, the theme default, the logo, the loader, the tools and this document are
QUBIQOIN work. Nothing of the upstream mark, its paths or its imagery is used.
