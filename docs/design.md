# QBQ design system

**QBQ** is the public name, **QBQ** is the ticker and **QUBIQOIN** is the network.
One QBQ equals 100 million qubits. Use QBQ beside a balance and QBQ in headings.
Keep the network name in protocol identifiers, existing filenames and links.

[Open the logo files](../design/assets/brand/) · [Choose a GitHub avatar](#github-profile-pictures) · [Preview locally](#preview)

![QBQ. Built for today. Aiming for 1,000 years.](../design/assets/icons/readme-banner-dark.png)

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

1. Place readable content on solid surfaces. Reserve the raised layer for menus and dialogs.
2. Use hairlines for decoration. Use `--line-strong` to identify controls.
3. Align cards to a 4 px grid and amounts to tabular numerals. Keep currency units visible.
4. Reserve red for primary actions and the mark. Add an icon and explicit text to warnings,
   errors, confirmations and trading directions so every state remains clear without colour.
5. Keep motion optional. Honor reduced motion and use the lower effects setting on weak devices.
6. Label the network and the source of live data. Show an unavailable value as a dash.
   A zero should mean the wallet or node actually returned zero.

## Themes

The site and wallet default to dark. The desktop wallet supplies its saved theme before the first paint. The toggle stores the reader’s choice.

* `:root` and `[data-theme="light"]` define the light theme; `[data-theme="dark"]` defines
  dark. A `data-theme` attribute on any element re-themes its subtree, which the preview uses
  to show the logo on both backgrounds at once.
* `theme-init.js` runs synchronously in `<head>`. It reads `localStorage["qbq-theme"]`
  (`light` or `dark`); anything else, including nothing, gives dark. **The operating system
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

Use the semantic tokens in [tokens.css](../design/assets/tokens.css) for controls.
The live swatches in the local preview follow both themes.

| Role | Colour | Where to use it |
|---|---|---|
| Crimson | `#d90927` | White text on primary buttons in both themes, mark and focus on light |
| Scarlet | `#ff3046` | Mark and focus on dark, red avatar background |
| Red | `#ed142e` | Single-colour mark and red app tile |
| Ink | `#0b0b0d` | Dark canvas, tail of the mark on light |
| Graphite | `#161618` | Dark cards |
| White | `#ffffff` | Light cards, tail of the mark on dark |

The `--brand-blue*` constants and `-blue` artwork filenames remain for compatibility.
They now select shades of red. New styles should use role names such as `--accent`,
`--btn-primary-bg` and `--link`. Each has its own contrast requirements.

### Token values

| Token | Light | Dark |
|---|---|---|
| `--bg-app` (page) | `#f8f8fa` | `#0b0b0d` |
| `--bg-card` (surface) | `#ffffff` | `#161618` |
| `--bg-card-2` | `#ffffff` | `#1c1c1f` |
| `--bg-pop` (elevated surface) | `#ffffff` | `#1c1c1f` |
| `--bg-inset` | `rgba(18, 18, 21, .035)` | `#101012` |
| `--bg-raised` | `rgba(18, 18, 21, .06)` | `#28282b` |
| `--bg-hover` | `rgba(18, 18, 21, .05)` | `#242427` |
| `--bg-field` | `#ffffff` | `#101012` |
| `--bg-code` (code and mono surface) | `#f2f2f4` | `#141518` |
| `--bg-disabled` | `#edeef1` | `#1c1c1f` |
| `--bg-float` | `rgba(255, 255, 255, .88)` | `rgba(22, 22, 24, .92)` |
| `--bg-float-low` | `#ffffff` | `#161618` |
| `--bg-solid` | `#f8f8fa` | `#161618` |
| `--text-primary` | `#121215` | `#f3f4f6` |
| `--text-secondary` | `#44444d` | `#c8cad1` |
| `--text-tertiary` (muted) | `#5c5d68` | `#a6a9b1` |
| `--text-disabled` | `#73747a` | `#838690` |
| `--ink-2` (far end of the headline gradient) | `#3a3941` | `#c2c5cd` |
| `--line` (hairline, decorative) | `rgba(18, 18, 21, .10)` | `#303034` |
| `--line-mid` (dialogs, selected segment) | `rgba(18, 18, 21, .20)` | `#4a4c54` |
| `--line-strong` (border of controls) | `#70847e` | `#787c86` |
| `--line-solid` | `#ebebed` | `#303034` |
| `--line-disabled` | `#dfdfe2` | `#41434a` |
| `--btn-primary-bg` | `#d90927` | `#d90927` |
| `--btn-primary-bg-hover` | `#b70823` | `#c00723` |
| `--btn-primary-bg-active` | `#960719` | `#a90621` |
| `--btn-primary-text` | `#ffffff` | `#ffffff` |
| `--btn-primary-line` | `transparent` | `#ff5365` |
| `--btn-fill` (secondary button) | `#ffffff` | `#1c1c1f` |
| `--btn-fill-hover` | `#f5f5f7` | `#303137` |
| `--danger-bg` / `--danger-bg-hover` / `--danger-text` | `#b91c1c` / `#991b1b` / `#ffffff` | `#b91c1c` / `#991b1b` / `#ffffff` |
| `--accent` | `#d90927` | `#ff3046` |
| `--accent-text` | `#b70823` | `#ff6473` |
| `--accent-soft` | `rgba(217, 9, 39, .09)` | `rgba(255, 48, 70, .08)` |
| `--accent-line` | `rgba(217, 9, 39, .38)` | `rgba(255, 48, 70, .34)` |
| `--link` / `--link-hover` | `#b70823` / `#960719` | `#ff6473` / `#ffa1a9` |
| `--focus-color` / `--focus-gap` | `#d90927` / `#ffffff` | `#ff3046` / `#0b0b0d` |
| `--status-success` / `-bg` / `-line` | `#047857` / `#e7f7ef` / `#9ad9bd` | `#34d399` / `rgba(52, 211, 153, .12)` / `#164e3b` |
| `--status-warning` / `-bg` / `-line` | `#92400e` / `#fff4d6` / `#efcb74` | `#fbbf24` / `rgba(251, 191, 36, .12)` / `#5a4512` |
| `--status-error` / `-bg` / `-line` | `#b91c1c` / `#fdecec` / `#f0b1b1` | `#f87171` / `rgba(248, 113, 113, .13)` / `#6b2530` |
| `--chart-1` to `--chart-5` | `#d90927` / `#51515a` / `#9a4254` / `#6c6c77` / `#b45309` | `#ff5265` / `#d7d7df` / `#ff9f89` / `#a6a9b1` / `#fbbf24` |
| `--chart-grid` / `--chart-fill` | `rgba(18, 18, 21, .10)` / `rgba(217, 9, 39, .16)` | `rgba(231, 233, 240, .12)` / `rgba(255, 82, 101, .13)` |
| `--scrim` (overlay behind dialogs) | `rgba(18, 18, 21, .48)` | `rgba(0, 0, 0, .68)` |
| `--shadow-card` | `0 1px 2px rgba(18, 18, 21, .05), 0 14px 30px -22px rgba(18, 18, 21, .22)` | `0 1px 0 rgba(0, 0, 0, .5), 0 22px 44px -30px rgba(0, 0, 0, .9)` |
| `--shadow-pop` | `0 0 0 1px rgba(18, 18, 21, .06), 0 24px 60px -14px rgba(18, 18, 21, .28), 0 8px 20px -8px rgba(18, 18, 21, .14)` | `0 0 0 1px rgba(231, 233, 240, .08), 0 24px 70px -12px rgba(0, 0, 0, .85), 0 8px 24px -8px rgba(0, 0, 0, .7)` |

The `--focus-ring` style puts 2 px of `--focus-gap` before 2 px of `--focus-color`.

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
| Body text on page | `#121215` on `#f8f8fa` | 17.63 | `#f3f4f6` on `#0b0b0d` | 17.87 | 4.5 |
| Body text on surface | `#121215` on `#ffffff` | 18.70 | `#f3f4f6` on `#161618` | 16.42 | 4.5 |
| Body text on elevated surface | `#121215` on `#ffffff` | 18.70 | `#f3f4f6` on `#1c1c1f` | 15.45 | 4.5 |
| Body text on code surface | `#121215` on `#f2f2f4` | 16.72 | `#f3f4f6` on `#141518` | 16.59 | 4.5 |
| Secondary text on page | `#44444d` on `#f8f8fa` | 9.08 | `#c8cad1` on `#0b0b0d` | 12.01 | 4.5 |
| Secondary text on surface | `#44444d` on `#ffffff` | 9.63 | `#c8cad1` on `#161618` | 11.04 | 4.5 |
| Secondary text on inset (on the page) | `#44444d` on `#f0f0f2` | 8.46 | `#c8cad1` on `#101012` | 11.61 | 4.5 |
| Secondary text on raised (in a card) | `#44444d` on `#f1f1f1` | 8.51 | `#c8cad1` on `#28282b` | 8.98 | 4.5 |
| Muted text on page | `#5c5d68` on `#f8f8fa` | 6.15 | `#a6a9b1` on `#0b0b0d` | 8.36 | 4.5 |
| Muted text on surface | `#5c5d68` on `#ffffff` | 6.52 | `#a6a9b1` on `#161618` | 7.69 | 4.5 |
| Muted text on elevated surface | `#5c5d68` on `#ffffff` | 6.52 | `#a6a9b1` on `#1c1c1f` | 7.23 | 4.5 |
| Muted text on inset (on the page) | `#5c5d68` on `#f0f0f2` | 5.73 | `#a6a9b1` on `#101012` | 8.08 | 4.5 |
| Muted text on raised (in elevated) | `#5c5d68` on `#f1f1f1` | 5.76 | `#a6a9b1` on `#28282b` | 6.25 | 4.5 |
| Placeholder on field | `#5c5d68` on `#ffffff` | 6.52 | `#a6a9b1` on `#101012` | 8.08 | 4.5 |
| Headline gradient end on page | `#3a3941` on `#f8f8fa` | 10.75 | `#c2c5cd` on `#0b0b0d` | 11.39 | 3.0 |
| Primary button text, default | `#ffffff` on `#d90927` | 5.23 | `#ffffff` on `#d90927` | 5.23 | 4.5 |
| Primary button text, hover | `#ffffff` on `#b70823` | 6.83 | `#ffffff` on `#c00723` | 6.37 | 4.5 |
| Primary button text, active | `#ffffff` on `#960719` | 8.97 | `#ffffff` on `#a90621` | 7.68 | 4.5 |
| Primary button edge on surface, default | `#d90927` on `#ffffff` | 5.23 | `#ff5365` on `#161618` | 5.75 | 3.0 |
| Primary button edge on elevated, active | `#960719` on `#ffffff` | 8.97 | `#ff5365` on `#1c1c1f` | 5.41 | 3.0 |
| Secondary button text | `#121215` on `#ffffff` | 18.70 | `#f3f4f6` on `#1c1c1f` | 15.45 | 4.5 |
| Danger button text | `#ffffff` on `#b91c1c` | 6.47 | `#ffffff` on `#b91c1c` | 6.47 | 4.5 |
| Link on page | `#b70823` on `#f8f8fa` | 6.44 | `#ff6473` on `#0b0b0d` | 6.86 | 4.5 |
| Link on surface | `#b70823` on `#ffffff` | 6.83 | `#ff6473` on `#161618` | 6.30 | 4.5 |
| Link on code surface | `#b70823` on `#f2f2f4` | 6.11 | `#ff6473` on `#141518` | 6.37 | 4.5 |
| Accent text on its tint (on the page) | `#b70823` on `#f5e2e7` | 5.53 | `#ff6473` on `#1f0e12` | 6.49 | 4.5 |
| Accent indicator on its tint (in a card) | `#d90927` on `#fce9ec` | 4.47 | `#ff3046` on `#29181c` | 4.65 | 3.0 |
| Success text on its tint (in a card) | `#047857` on `#e7f7ef` | 4.95 | `#34d399` on `#1a2d27` | 7.57 | 4.5 |
| Success text on surface | `#047857` on `#ffffff` | 5.48 | `#34d399` on `#161618` | 9.40 | 4.5 |
| Warning text on its tint (in a card) | `#92400e` on `#fff4d6` | 6.47 | `#fbbf24` on `#312a19` | 8.48 | 4.5 |
| Warning text on surface | `#92400e` on `#ffffff` | 7.09 | `#fbbf24` on `#161618` | 10.83 | 4.5 |
| Error text on its tint (in a card) | `#b91c1c` on `#fdecec` | 5.66 | `#f87171` on `#332224` | 5.44 | 4.5 |
| Error text on its tint (elevated) | `#b91c1c` on `#fdecec` | 5.66 | `#f87171` on `#39272a` | 5.08 | 4.5 |
| Error text on surface | `#b91c1c` on `#ffffff` | 6.47 | `#f87171` on `#161618` | 6.53 | 4.5 |
| Success text on code surface (copied) | `#047857` on `#f2f2f4` | 4.90 | `#34d399` on `#141518` | 9.50 | 4.5 |
| Focus ring against page | `#d90927` on `#f8f8fa` | 4.93 | `#ff3046` on `#0b0b0d` | 5.40 | 3.0 |
| Focus ring against surface | `#d90927` on `#ffffff` | 5.23 | `#ff3046` on `#161618` | 4.96 | 3.0 |
| Focus gap against primary button | `#ffffff` on `#d90927` | 5.23 | `#0b0b0d` on `#d90927` | 3.76 | 3.0 |
| Strong border against surface | `#70847e` on `#ffffff` | 3.97 | `#787c86` on `#161618` | 4.32 | 3.0 |
| Strong border against page | `#70847e` on `#f8f8fa` | 3.74 | `#787c86` on `#0b0b0d` | 4.71 | 3.0 |
| Strong border against elevated surface | `#70847e` on `#ffffff` | 3.97 | `#787c86` on `#1c1c1f` | 4.07 | 3.0 |
| Disabled text on disabled fill | `#73747a` on `#edeef1` | 4.02 | `#838690` on `#1c1c1f` | 4.68 | 3.0 |
| Chart series 1 on surface | `#d90927` on `#ffffff` | 5.23 | `#ff5265` on `#161618` | 5.72 | 3.0 |
| Chart series 2 on surface | `#51515a` on `#ffffff` | 7.85 | `#d7d7df` on `#161618` | 12.63 | 3.0 |
| Chart series 4 on surface | `#6c6c77` on `#ffffff` | 5.19 | `#a6a9b1` on `#161618` | 7.69 | 3.0 |
| Hairline against surface (decorative) | `#e7e7e8` on `#ffffff` | 1.23 | `#303034` on `#161618` | 1.38 | - |

The complete list is printed by `python tools/design/contrast_check.py` (add `--markdown`
for tables). When a component needs a pairing that is not declared in the script, add it to
`PAIRINGS` first.

### Choosing a token

Use `--accent-text` for lettering on tinted backgrounds. Use `--accent-soft` behind an
active section, `--focus-ring` for keyboard focus and `--status-*` for status messages.
Pair an error with a message and an icon. A buy or sell order always needs a written side.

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
| `.gk-*`, `[data-tone]` | Chart parts (line, area, bars, grid, axis, tooltip); red leads, `data-tone="1"` to `"5"` picks a series. |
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

The QBQ mark consists of an open hexagonal ring and a separate
diagonal. The two paths sit on a 64 × 64 grid. The vertical strokes span 14
units each. The 45-degree tail runs from (25, 25) to (62, 62). The gap around
the tail keeps the shapes distinct in single-colour print.

### Colours and contrast

In filenames, “light” and “dark” refer to the background. Contrast ratios are
measured with the relative luminance calculation in `tools/design/contrast_check.py`.

| Background | Ring | Tail | Wordmark |
|---|---|---|---|
| Ink `#0b0b0d` | Scarlet `#ff3046` (5.40:1) | White `#ffffff` (19.66:1) | White `#ffffff` |
| Off-white `#f8f8fa` | Crimson `#d90927` (4.93:1) | Ink `#0b0b0d` (18.54:1) | Ink `#0b0b0d` |

### Files

The vector originals in `design/assets/brand/` have no external references,
raster data or font dependency. The wordmark uses the outlines of Space Grotesk Bold.
The generator in `tools/design/build_brand.py` defines both shapes and letters.

| File | Use |
|---|---|
| `qubiqoin-mark.svg` | A single colour inherited from the surrounding SVG. |
| `qubiqoin-mark-ink.svg`, `-white.svg`, `-blue.svg` | Fixed ink, white and red versions. |
| `qubiqoin-mark-on-light.svg`, `-on-dark.svg` | The two-colour Q on a transparent background. |
| `qubiqoin-tile-dark.svg`, `-light.svg`, `-blue.svg` | Rounded dark, light and red tiles at three-quarter scale. |
| `qubiqoin-tile-small.svg` | A larger scarlet and white Q on black for browser tabs and icons up to 48 px. |
| `qubiqoin-wordmark-light.svg`, `-dark.svg` | QBQ lettering, 148 × 54. |
| `qubiqoin-lockup-horizontal-light.svg`, `-dark.svg` | Mark with lettering, 226 × 64. |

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
| `design/assets/icons/` | SVG, PNG and ICO favicons, 16 native Windows sizes from 16 to 256 px, Apple touch icon, 128, 192 and 512 px app icons and a maskable 512 px icon. The wallet and setup windows share `icon-192.png`. |
| `design/assets/icons/` | Social cards at 1200 × 630 and 1200 × 600, GitHub social preview at 1280 × 640, avatar at 1024 × 1024 and both README banners at 1280 × 320. |

The generator rasterises SVG with resvg. It outlines the social headline and
captions from the bundled fonts with fontTools. The globe mesh and orbit paths
are generated directly from projected coordinates. Web, desktop and extension
builds consume the checked-in artwork.

### GitHub profile pictures

For the default profile, download [github-avatar.png](../design/assets/icons/github-avatar.png).
The file is identical to the dark 1024 px export. In GitHub, centre the image and keep
the zoom at its minimum. These square PNGs already include the margin for a circular crop.
Choose **Extra margin** if you want the diagonal to sit farther from the edge.

| Preview | Background | Mark scale | PNG |
|---|---|---:|---|
| <img src="../design/assets/brand/png/qubiqoin-github-dark-512.png" width="72" alt="Dark QBQ avatar"> | Dark | 66% | [1024 px](../design/assets/brand/png/qubiqoin-github-dark-1024.png) · [512 px](../design/assets/brand/png/qubiqoin-github-dark-512.png) |
| <img src="../design/assets/brand/png/qubiqoin-github-light-512.png" width="72" alt="Light QBQ avatar"> | Light | 66% | [1024 px](../design/assets/brand/png/qubiqoin-github-light-1024.png) · [512 px](../design/assets/brand/png/qubiqoin-github-light-512.png) |
| <img src="../design/assets/brand/png/qubiqoin-github-red-512.png" width="72" alt="Red QBQ avatar"> | Red | 66% | [1024 px](../design/assets/brand/png/qubiqoin-github-red-1024.png) · [512 px](../design/assets/brand/png/qubiqoin-github-red-512.png) |
| <img src="../design/assets/brand/png/qubiqoin-github-wide-512.png" width="72" alt="Extra margin QBQ avatar"> | Extra margin | 56% | [1024 px](../design/assets/brand/png/qubiqoin-github-wide-1024.png) · [512 px](../design/assets/brand/png/qubiqoin-github-wide-512.png) |

Use [github-social-preview.png](../design/assets/icons/github-social-preview.png) for the
repository link card. The [dark](../design/assets/icons/readme-banner-dark.png) and
[light](../design/assets/icons/readme-banner-light.png) banners fit the README.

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

## The Bloch sphere

The [post-quantum page](../website/pages/com/post-quantum.html) illustrates a quantum bit
with a Bloch sphere. The name *qubit* also denotes the smallest amount of QBQ. The image
illustrates the quantum concept. Payment amounts use ordinary integers.

| Part | What it is |
|---|---|
| Sphere | Thin glass: a faint body that darkens towards the edge, a fresnel rim, a 1 px outline and a thin bright arc inside the upper left edge. |
| Wireframe | Latitudes every 30 degrees and meridians every 30 degrees (half a step off the middle, ending at 72 degrees so they do not crowd the poles). The near side is drawn stronger than the far side, seen through the glass. The equator is the strongest line; the equatorial plane is a faint tint. |
| Poles | A dot at each pole on the vertical axis, labelled `\|0>` above and `\|1>` below in strokes (no font). The labels are left out when the slot is too small to read them (the wallet's emblems). |
| State vector | From the centre to the surface, in the text colour, with the tip as a small dot with a white core and a soft halo. Dashed lines drop from the tip to the equatorial plane and back to the centre (the textbook construction of the two angles). |
| Motion | Precession about the vertical axis, one turn in 26 s, with a slow nod of the polar angle (0.70 rad, plus or minus 0.12, period 41 s): the motion of a spin in a steady field. Under a third of a degree per frame. A trail on the surface shows the last 9.3 s of the path and fades with age. |
| Mark | The Q faces the reader throughout the animation. The live sphere uses crimson on light and scarlet on dark. The renderer reserves a central exclusion radius of 51.6 grid units. The state vector’s tip stays outside that area throughout the pointer movement tested in `website/tests/bloch.test.mjs`. |
| Lattice | A faint skewed lattice of points behind the sphere, a nod to the lattice signatures (ML-DSA); dimmer through the glass, fading out before the edge of the slot. |
| Depth | Orthographic view from 0.30 rad above the equator; a soft shadow under the sphere; with a fine pointer the view leans up to 0.14 rad towards it and the lattice shifts the other way. |

The central Q uses scarlet on dark and crimson on light. The lines, rim and lattice use `--accent`, the vector `--text-primary`,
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
| Effects on, motion allowed and WebGL available | The live sphere replaces the still picture once a frame is drawn. |
| Reduced motion, low effects or a renderer failure | The static SVG remains visible. |
| Narrow screens | The post-quantum article stacks the sphere and caption vertically. |

The renderer caps resolution at twice the CSS dimensions and pauses when the
canvas leaves the viewport or the tab becomes hidden.

## Landing pages

The [network homepage](../website/pages/com/home.html) opens with a dimensional QBQ mark on a graphite base
and the line “Built for today. Aiming for 1,000 years.” The first two actions lead to the wallet
and the whitepaper. Navigation links to Chrome, Q-ID, Explorer, News and
Developer Center. The chain search sits beside live country counts.

| Section | What it is | Data |
|---|---|---|
| Hero | Animated QBQ mark, search form and live DNA map | `website/medallion.py`, `/v1/netmap` |

| Network strip | Seven figures: height, hashrate, difficulty (exact, from the API's decimal string), average block time, DNA observed, issued of 21,000,000, mempool | `/v1/info` (site.js), `/v1/netmap` `nodes_total` (home.js) |
| Latest blocks and transactions | Two lists of six rows; waiting transactions first, then those of the latest blocks that carry any; every row links to the explorer | `/v1/blocks`, `/v1/mempool`, `/v1/block/{h}` |
| DNA Map | The globe of `netmap3d.js` with the counts per country; the flat map of `network.js` where 3D may not run | `/v1/netmap` |
| Why post-quantum | The two signature cards with the sizes from the specification, the rule, and the PQ-DUAL diagram | build time |
| Mining | A wallet screenshot, the reward rule in one sentence, and a calculator teaser (`calc.js`) fed by the live hashrate and subsidy | `/v1/info` |
| Emission | Four facts and the 3D bars of `emission3d.js` | build time; the current height when known |
| Q-ID, wallet, integrators, comparison, security and audits, open source and founder | Static text, two wallet screenshots, links to the internal review reports | none |

The [software homepage](../website/pages/org/home.html) shares the identity and
provides platform-specific downloads and documentation.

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
flat pictures stay. Use fresh screenshots with their dimensions declared. Keep private keys, personal
addresses and recovery phrases out of public captures.

**Surfaces.** The search card and the signature cards carry a faint accent gradient from
`--accent-soft` into the card colour; cards over bands use `--glass-rim` with `--shadow-card`
or `--shadow-pop`; sections alternate between the page and `.band.tint` with the drifting grid.
Brand illustrations and logos use the colours in the logo table.

## Preview

`design/preview/index.html` is a self-contained page (relative paths, strict CSP) showing
both themes with a toggle, the colour roles read live from the tokens, the type scale,
buttons in every state, fields, cards, a balance figure, status pills and notices, a long
hash with a copy button, a chart, the search panel, the logo at all sizes on light and
dark, the GitHub avatar crops with PNG downloads, the construction grid and the loader. `?theme=dark`, `?fx=low` and `?capture=1`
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
| Wordmark layout or colours | `lettering` and `lockup` in `tools/design/build_brand.py` | `build_brand.py` |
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
