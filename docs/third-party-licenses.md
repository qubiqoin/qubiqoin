# Third-party licenses

Everything in this repository that was not written for QUBIQOIN is listed here with its
license and its source. Add an entry in the same change that adds the material.

## Fonts

Shipped in `design/assets/fonts/` as WOFF2 files, with the license text of each family next
to them. The files are byte-identical to the ones in the upstream Genoryn Krypton repository
(`design/assets/fonts/`), from which they were copied. They are subsets (Latin, Latin
Extended, Cyrillic) selected in CSS by `unicode-range`. None of the three license texts
declares a Reserved Font Name.

| Family | Files | Version in the files | Copyright | License | Source |
|---|---|---|---|---|---|
| Space Grotesk | `space-grotesk-600.woff2`, `space-grotesk-700.woff2`, `space-grotesk-latin-ext.woff2` | 2.000 | Copyright 2020 The Space Grotesk Project Authors | SIL Open Font License 1.1, `design/assets/fonts/SpaceGrotesk-OFL.txt` | https://github.com/floriankarsten/space-grotesk |
| Inter | `inter-400.woff2`, `inter-600.woff2`, `inter-latin-ext.woff2`, `inter-cyrillic.woff2` | 4.001 | Copyright (c) 2016 The Inter Project Authors | SIL Open Font License 1.1, `design/assets/fonts/Inter-OFL.txt` | https://github.com/rsms/inter |
| JetBrains Mono | `jetbrains-mono-400.woff2`, `jetbrains-mono-latin-ext.woff2`, `jetbrains-mono-cyrillic.woff2` | 2.211 | Copyright 2020 The JetBrains Mono Project Authors | SIL Open Font License 1.1, `design/assets/fonts/JetBrainsMono-OFL.txt` | https://github.com/JetBrains/JetBrainsMono |

Where the fonts end up besides the font files themselves:

* **Outlines in the logo files.** The word QUBIQOIN in
  `design/assets/brand/qubiqoin-wordmark-*.svg` and `qubiqoin-lockup-horizontal-*.svg` is
  stored as outlines of Space Grotesk Bold glyphs, and the primary line in the lockups as
  outlines of Inter Regular glyphs. The Open Font License places no restriction on documents
  and artwork made with a font.
* **Text in generated images.** The social cards and README banners in
  `design/assets/icons/` and the PNG copies of the wordmarks are drawn from the same
  outlines.
* **The brand kit.** `design/dist/qubiqoin-brand-kit.zip` (a build output, not tracked)
  bundles the five Latin font files used by its `brand-guide.html` together with the three
  license texts, as the license requires when the fonts are redistributed.

The license texts must stay next to the font files wherever the files are copied, including
the wallet's bundle and the deployed websites.

## Upstream project: Genoryn Krypton

QUBIQOIN is derived from Genoryn Krypton (see `NOTICE` and `docs/source-baseline.md`), which
is licensed under Apache-2.0 or MIT at the user's option (`LICENSE-APACHE`, `LICENSE-MIT`).
In the design system the following files are adapted from files of that project and stay
under the same terms:

| File here | Adapted from (upstream `design/assets/`) | What was kept |
|---|---|---|
| `design/assets/tokens.css` | `tokens.css` | The token names and the file's structure; the `@font-face` rules, rewritten to one rule per weight. All colour values are new. |
| `design/assets/fx.css` | `fx.css` | The class names and the structure of surfaces, controls, charts and the search panel. |
| `design/assets/fx.js` | `fx.js` | The background layer, the scroll reveal and the cursor light. |
| `design/assets/theme-init.js` | `theme-init.js` | The idea and the weak-device rule; the script was rewritten. |

Nothing of the upstream logo is used: the QUBIQOIN mark, tiles, wordmark, loader, social
images and the grain tile (`design/assets/noise.png`, generated from a fixed random seed)
are original QUBIQOIN work.

## Build-time tools

Not shipped with QUBIQOIN, only used to build the design assets: Python with Pillow
(MIT-CMU), numpy (BSD-3-Clause), fontTools (MIT) and brotli (MIT); Node.js; and a locally
installed Chromium browser (Microsoft Edge) for the preview screenshots.
